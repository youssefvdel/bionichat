//! True window corners on Linux, where the transparent-window path can be
//! unavailable.
//!
//! `WindowOptions { transparent: true }` plus a rounded root surface is the
//! whole job on a desktop whose surface composites alpha: the corners show the
//! desktop because the app draws nothing there. Some X11 stacks report only
//! `CompositeAlphaMode::Opaque` — this box does, on both Vulkan and GL over
//! Xvfb — and Rune then logs `transparency unavailable` and paints the window
//! opaque, so the same corners come out black and square.
//!
//! The X11 SHAPE extension is the standard fallback: clip the window itself to
//! the same rounded rectangle (bounding shape, so the corners are not clickable
//! either). It is best effort and never fatal — no SHAPE, or no window we can
//! find, leaves an ordinary square window and one line in the log.
//!
//! On a desktop where the transparent path does work this still cuts the same
//! arc, one pixel of antialiasing harder; the runtime does not expose its
//! surface alpha mode to the app, so the shape cannot skip itself there. The
//! radius matches `Kit::radius.lg`, which is what `window::view` rounds to.

#[cfg(target_os = "linux")]
pub fn follow_corners(radius: u16) {
    std::thread::spawn(move || {
        if let Err(error) = watch(radius) {
            eprintln!("bionichat: window shape: {error}");
        }
    });
}

#[cfg(not(target_os = "linux"))]
pub fn follow_corners(_radius: u16) {}

#[cfg(target_os = "linux")]
fn watch(radius: u16) -> Result<(), String> {
    use std::time::Duration;

    use x11rb::connection::Connection;
    use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
    use x11rb::protocol::xproto::ClipOrdering;
    use x11rb::protocol::xproto::{ConnectionExt as _, Rectangle};

    let (connection, screen) =
        x11rb::connect(None).map_err(|error| format!("cannot open the display: {error}"))?;
    let root = connection.setup().roots[screen].root;
    let screen_width = connection.setup().roots[screen].width_in_pixels;
    let screen_height = connection.setup().roots[screen].height_in_pixels;

    // The window does not exist when the app is built; wait for it.
    let mut window = None;
    for _ in 0..600 {
        if let Some(found) = find_window(&connection, root)? {
            window = Some(found);
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let Some(window) = window else {
        return Err("no bionichat window appeared".to_string());
    };

    let mut applied: Option<(u16, u16, bool)> = None;
    loop {
        let geometry = connection
            .get_geometry(window)
            .map_err(|error| format!("cannot read the window geometry: {error}"))?
            .reply()
            .map_err(|error| format!("cannot read the window geometry: {error}"))?;
        let (width, height) = (geometry.width, geometry.height);
        // A maximized window owns the screen edges: square, like the view.
        let maximized = width >= screen_width && height >= screen_height;
        let wanted = (width, height, maximized);
        if applied != Some(wanted) {
            let rects = if maximized {
                vec![Rectangle {
                    x: 0,
                    y: 0,
                    width,
                    height,
                }]
            } else {
                rounded(width, height, radius)
            };
            // The window manager reparents the client into a frame of its own,
            // and that frame paints the hole the shape leaves. Shape it too,
            // when it is the same rectangle: `_NET_FRAME_EXTENTS` is 0 for a
            // borderless window, so there is nothing to offset.
            for target in [
                Some(window),
                frame_of(&connection, window, root, (width, height))?,
            ]
            .into_iter()
            .flatten()
            {
                connection
                    .shape_rectangles(
                        SO::SET,
                        SK::BOUNDING,
                        ClipOrdering::UNSORTED,
                        target,
                        0,
                        0,
                        &rects,
                    )
                    .map_err(|error| format!("cannot set the window shape: {error}"))?;
            }
            connection
                .flush()
                .map_err(|error| format!("cannot flush the window shape: {error}"))?;
            applied = Some(wanted);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// The window manager's frame around `window`, when it is exactly the client's
/// rectangle. A decorated frame gets no shape: it is not ours to clip.
#[cfg(target_os = "linux")]
fn frame_of<C: x11rb::connection::Connection>(
    connection: &C,
    window: x11rb::protocol::xproto::Window,
    root: x11rb::protocol::xproto::Window,
    (width, height): (u16, u16),
) -> Result<Option<x11rb::protocol::xproto::Window>, String> {
    use x11rb::protocol::xproto::ConnectionExt as _;

    let parent = connection
        .query_tree(window)
        .map_err(|error| format!("cannot read the window tree: {error}"))?
        .reply()
        .map_err(|error| format!("cannot read the window tree: {error}"))?
        .parent;
    if parent == 0 || parent == root {
        return Ok(None);
    }
    let geometry = connection
        .get_geometry(parent)
        .map_err(|error| format!("cannot read the frame geometry: {error}"))?
        .reply()
        .map_err(|error| format!("cannot read the frame geometry: {error}"))?;
    if (geometry.width, geometry.height) == (width, height) {
        Ok(Some(parent))
    } else {
        Ok(None)
    }
}

/// The app's window, found by title. A window manager reparents a client into
/// its own frame, so the client is a grandchild of the root rather than a child:
/// the search walks the tree a few levels down.
#[cfg(target_os = "linux")]
fn find_window<C: x11rb::connection::Connection>(
    connection: &C,
    root: x11rb::protocol::xproto::Window,
) -> Result<Option<x11rb::protocol::xproto::Window>, String> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

    let mut level = vec![root];
    for _ in 0..4 {
        let mut next = Vec::new();
        for window in level {
            let tree = connection
                .query_tree(window)
                .map_err(|error| format!("cannot list the windows: {error}"))?
                .reply()
                .map_err(|error| format!("cannot list the windows: {error}"))?;
            for child in tree.children {
                let name = connection
                    .get_property(false, child, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 64)
                    .ok()
                    .and_then(|cookie| cookie.reply().ok())
                    .map(|property| String::from_utf8_lossy(&property.value).to_string())
                    .unwrap_or_default();
                if name == "bionichat" {
                    return Ok(Some(child));
                }
                next.push(child);
            }
        }
        level = next;
    }
    Ok(None)
}

/// A rounded rectangle as scanline rectangles: SHAPE regions are binary, so one
/// rectangle per pixel row is exactly the arc, without antialiasing (which the
/// shape extension has no concept of).
#[cfg(target_os = "linux")]
fn rounded(width: u16, height: u16, radius: u16) -> Vec<x11rb::protocol::xproto::Rectangle> {
    use x11rb::protocol::xproto::Rectangle;

    let r = i32::from(radius)
        .min(i32::from(width) / 2)
        .min(i32::from(height) / 2);
    if r <= 0 {
        return vec![Rectangle {
            x: 0,
            y: 0,
            width,
            height,
        }];
    }
    let mut rects = Vec::with_capacity(r as usize * 2 + 1);
    // The arc's inset for row `row` of the radius band.
    let inset = |row: f32| {
        let distance = (r as f32).powi(2) - row.powi(2);
        let arc = distance.max(0.0).sqrt();
        (r as f32 - arc).round() as u16
    };
    for y in 0..r {
        let left = inset(r as f32 - (y as f32 + 0.5));
        rects.push(Rectangle {
            x: left as i16,
            y: y as i16,
            width: width.saturating_sub(left * 2),
            height: 1,
        });
    }
    rects.push(Rectangle {
        x: 0,
        y: r as i16,
        width,
        height: height.saturating_sub(2 * r as u16),
    });
    for y in 0..r {
        let left = inset(y as f32 + 0.5);
        rects.push(Rectangle {
            x: left as i16,
            y: (height - r as u16 + y as u16) as i16,
            width: width.saturating_sub(left * 2),
            height: 1,
        });
    }
    rects
}
