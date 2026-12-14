# Linux endurance run

Build the candidate with `cargo build --release --locked -p kea-app` in a clean
checkout. Use a disposable Linux runner with Xvfb, xauth, xdotool, xclip,
Python 3 and a Vulkan driver. Run from the repository root.

```sh
python3 scripts/soak-linux.py --seconds 120 --interval 5 > short.jsonl
python3 scripts/soak-linux.py > day.jsonl
```

The driver starts an isolated X server and temporary home. It opens a raw
output fixture and nine local Bash tabs. Every 30 seconds the fixture writes
1,000 numbered lines, about 2.88 million per day. Each cycle checks a different
draft through the clipboard, visits history, returns live and switches tabs.
A lost window, wrong draft, unexpected input to the fixture or application
exit fails the run. Keep stderr and the process exit status with the JSONL.

The header identifies the checkout and load. Record the hardware, graphics
driver and binary digest with each run. Compare peak RSS and median RSS per
hour, CPU core usage, direct children, open descriptors and temporary home
bytes against repeated runs on the same host. Copy round trips include the
driver's 400 ms pacing. They can expose stalls but do not measure frame time.

This workload does not certify SSH, tmux reconnects, close/reopen, seek latency,
selection stability or clean shutdown. The driver terminates its test process
at the end. Collect those results separately before release sign-off.
