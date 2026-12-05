# Postmortem: task-mx63c9ga-4194e9ce

Status: failed · attempts 1 · rejects 0
Gate: not-run · judge: not-run
Task folder: /home/youssefvdel/Projects/Bionichat/docs/tasks/task-mx63c9ga-4194e9ce

## Cause

build-report: /home/youssefvdel/Projects/Bionichat/docs/tasks/task-mx63c9ga-4194e9ce/build-report.yaml: build-report.steps[0].id: expected PLAN-<number>; build-report.steps[1].id: expected PLAN-<number>; build-report.steps[2].id: expected PLAN-<number>; build-report.checks[0].id: expected CHECK-<number>; build-report.checks[1].id: expected CHECK-<number>; build-report.checks[2].id: expected CHECK-<number>; build-report.checks[3].id: expected CHECK-<number>; build-report.checks[4].id: expected CHECK-<number>

## Impact

Run status: failed. Attempts: 1. Judge rejects: 0. Gate: not-run. Judge: not-run.
Unlanded worktree: /home/youssefvdel/.evolve/worktrees/task-mx63c9ga-4194e9ce.
Unverified acceptance: none — every acceptance criterion carried a command.

## Fix

Repair /home/youssefvdel/Projects/Bionichat/docs/tasks/task-mx63c9ga-4194e9ce/build-report.yaml: fix the cause, then rerun the task; the release gate re-reads the artifact and the judge re-runs the acceptance commands.

## Prevents the repeat

no runnable check covers this class: the contract carries no acceptance commands
