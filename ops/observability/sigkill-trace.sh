#!/usr/bin/env bash
set -euo pipefail

FTRACE_INSTANCE=/sys/kernel/tracing/instances/sigkill
LOG_DIR=/var/log/agentry
LOG="$LOG_DIR/sigkill-trace.log"

# Arm a dedicated ftrace instance (isolated buffer)
mkdir -p "$FTRACE_INSTANCE"

# Write the in-kernel filter: sig==9 (signal_generate events only)
echo 'sig==9' > "$FTRACE_INSTANCE/events/signal/signal_generate/filter"
echo 1 > "$FTRACE_INSTANCE/events/signal/signal_generate/enable"

# Enable OOM victim events (rare, but critical for attribution)
echo 1 > "$FTRACE_INSTANCE/events/oom/mark_victim/enable"

echo 1 > "$FTRACE_INSTANCE/tracing_on"

# Provision log dir root-only (install respects explicit perms, mkdir uses umask)
install -d -m 0750 -o root -g root "$LOG_DIR"

# Pre-create the log file with restricted perms ONLY IF IT DOES NOT ALREADY EXIST.
# The dash-e guard is load-bearing: with Restart=always an unconditional
# install/truncate would erase the accumulated forensic log on every crash-restart.
[ -e "$LOG" ] || install -m 0640 -o root -g root /dev/null "$LOG"

# Drain: append the instance trace_pipe, line-buffered, to $LOG.
# Append only — never truncate — to preserve forensic history across restarts.
exec stdbuf -oL cat "$FTRACE_INSTANCE/trace_pipe" >> "$LOG"
