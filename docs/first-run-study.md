# First-run study

Run the same build with three to five people who have never used Kea. Include
Windows and Linux, and people who use shells and coding assistants. Use a
disposable account and synthetic examples. Ask permission to take anonymous
notes. Keep recording, saved history and screen capture off. Never collect
commands, prompts, hostnames or clipboard contents.

## Tasks for participants

Start with the release page and README. Ask participants to think aloud.
Give one task at a time and let them try before offering help.

1. Install Kea and open a local shell. Identify where to edit a command and
   where to look for its output.
2. Print a greeting. Prepare two lines before sending either. Explain what you
   expect to happen if the shell cannot accept both lines.
3. Interact directly with a terminal program, then return to editing a draft.
4. With a disposable text receiver waiting, explain any warning you see. Cancel
   once, check your draft, then deliberately send the greeting once.
5. Find the first greeting, change it and leave it ready to send.
6. Where available, copy a line from a scrolling terminal app and reconnect
   to a disposable tmux session. Leave unrelated sessions alone.

## Observer notes

Preflight the warning task with a local text reader such as Python's
`input()` waiting for a single line. Stop if the receiver is uncertain.
Use only a prepared disposable session for reconnect testing. Ask which task
felt easier or harder than the person's usual workflow.

Record build, OS, experience category and an anonymous participant number.
For each task, mark independent, assisted, blocked or skipped. Note the first
hesitation, predicted outcome, actual outcome and help given. Mark unintended
delivery or lost work as severe. Record unavailable platform features separately
from user confusion. Remove the disposable data after each session.

Group repeated observations by task. Prioritize severe or repeated problems,
retest fixes with a fresh participant and link remaining polish issues.
Report counts with their denominators and keep skipped tasks separate.
