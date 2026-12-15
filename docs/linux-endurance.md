# Linux endurance run

Build the candidate with `cargo build --release --locked -p kea-app` in a clean
checkout. Use a disposable Linux runner with Xvfb, xauth, xdotool, xclip,
Python 3 and a Vulkan driver. Run from the repository root.

```sh
python3 scripts/soak-linux.py --seconds 120 --interval 5 --report short.jsonl
python3 scripts/soak-linux.py --report day.jsonl
```

The driver starts an isolated X server and temporary home. It opens a raw
output fixture and nine local Bash tabs. Every `--interval` seconds the fixture
writes 1,000 numbered lines, about 2.88 million per day at the default
30-second interval. Each cycle checks a different draft through the clipboard,
visits history, returns live and switches tabs. A lost window, wrong draft,
unexpected input to the fixture or application exit fails the run. The report
starts with a JSON header and then contains one JSON sample per cycle; stderr
and the process exit status are also part of the evidence.

For a quick, isolated regression check (not an endurance result):

```sh
python3 scripts/soak-linux.py --seconds 15 --interval 3 --report soak-15s.jsonl
```

The default release binary is `target/release/kea`; select another candidate
with `--binary`. The script requires `xvfb-run`, `xdotool`, `xclip`, Python 3
and a Vulkan-capable Linux graphics stack. It creates temporary settings,
memory and home directories and does not use the user's Kea or tmux state.

The header identifies the checkout and load. Record the hardware, graphics
driver and binary digest with each run. Compare peak RSS and median RSS per
hour, CPU core usage, direct children, open descriptors and temporary home
bytes against repeated runs on the same host. Copy round trips include the
driver's 400 ms pacing. They can expose stalls but do not measure frame time.

This workload does not certify SSH, tmux reconnects, close/reopen, seek latency,
selection stability or clean shutdown. The driver terminates its test process
at the end. Collect those results separately before release sign-off.

### Short development run

On 2026-12-15 the Linux x86_64 debug working tree based on `e5120b3`
completed `--seconds 30 --interval 1` under Xvfb with software Vulkan and
12 logical CPUs. Across 12 samples, ten children remained present; median
RSS was 459,505,664 bytes, peak RSS 459,767,808 bytes and peak temporary
home usage 2,154,875 bytes. This checks the harness and short-run liveness;
it cannot establish a long-term memory trend or a release performance budget.
