# Postmortem: task-mx61usu1-3553c786

Status: failed · attempts 1 · rejects 0
Gate: not-run · judge: not-run
Task folder: /home/youssefvdel/Projects/Bionichat/docs/tasks/task-mx61usu1-3553c786

## Cause

build-report: /home/youssefvdel/Projects/Bionichat/docs/tasks/task-mx61usu1-3553c786/build-report.yaml: build-report.steps[0].id: expected PLAN-<number>; build-report.steps[1].id: expected PLAN-<number>; build-report.steps[2].id: expected PLAN-<number>; build-report.steps[3].id: expected PLAN-<number>; build-report.steps[4].id: expected PLAN-<number>; build-report.steps[5].id: expected PLAN-<number>; build-report.steps[6].id: expected PLAN-<number>; build-report.steps[7].id: expected PLAN-<number>; build-report.checks[0].id: expected CHECK-<number>; build-report.checks[1].id: expected CHECK-<number>; build-report.checks[2].id: expected CHECK-<number>; build-report.checks[3].id: expected CHECK-<number>; build-report.checks[4].id: expected CHECK-<number>; build-report.checks[5].id: expected CHECK-<number>; build-report.checks[6].id: expected CHECK-<number>; build-report.checks[7].id: expected CHECK-<number>; build-report.checks[8].id: expected CHECK-<number>

## Impact

Run status: failed. Attempts: 1. Judge rejects: 0. Gate: not-run. Judge: not-run.
Unlanded worktree: /home/youssefvdel/.evolve/worktrees/task-mx61usu1-3553c786.
Unverified acceptance: ACC-1, ACC-2, ACC-3, ACC-4, ACC-5, ACC-6, ACC-7 — the contract carries no command for these.

## Fix

Repair /home/youssefvdel/Projects/Bionichat/docs/tasks/task-mx61usu1-3553c786/build-report.yaml: fix the cause, then rerun the task; the release gate re-reads the artifact and the judge re-runs the acceptance commands.

## Prevents the repeat

no runnable check covers this class: ACC-1, ACC-2, ACC-3, ACC-4, ACC-5, ACC-6, ACC-7
