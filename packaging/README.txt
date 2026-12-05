bionichat — first run
=====================

1. Keep this folder. The .exe runs from here, and it is the whole install:
   there is nothing to install and no administrator rights are needed.

2. Run bionichat.exe. Windows shows "Windows protected your PC" for a
   downloaded program that is not code-signed. Choose More info -> Run anyway.

3. The app serves your machine to chat apps. In Settings -> Connection, turn
   the public link on and add the address to your chat app (ChatGPT, Claude),
   which walks you through the consent page.

Updates
-------
Settings -> About -> Check for updates downloads the next build and restarts
into it. The download is verified against a signed manifest before anything is
replaced, and the build you were running is kept in
%LOCALAPPDATA%\bionichat\updates\previous for a manual restore.

Files
-----
bionichat.exe   the app, the built-in tools, and the tunnel — one process.
README.txt      this file.

State lives in %LOCALAPPDATA%\bionichat: your sessions, the servers you added,
your OAuth grants and your settings. Replacing bionichat.exe never touches it.
