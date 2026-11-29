# CLEAN-1 live proof, round 14 (merged tip c8ae444, code 723fbbf)

Re-run of the round-13 walk on the current integration build (`warshad` built from 723fbbf, fresh
CARGO_TARGET_DIR) with real OpenCode (`opencode/big-pickle`), private HOME and fresh OpenCode database,
`WARSHA_CODING_BACKEND=opencode`, planning/review roles routed to the fake provider, gates approved
programmatically, `max_parallel_agents=4`.

Result: run reached `feedback completed`. All 4 subtasks `succeeded`, each persisted a
`swarm_coding_result` with `backend=opencode`, non-empty `files_changed`/`diff`
(`src/scaffold.rs`, `src/domain.rs`, `src/engine.rs`, `src/provider.rs`); 0 failed SessionEnded events (no
cold-start retry needed this time). The run worktree held the four merged modules; the integration
checkout stayed clean. The four modules copied into a scratch crate with a test module: 4 tests passed
(`scratch-test.log`: add saturation, Money::checked_add overflow, apply_fee 10000/250 -> Some(10250) and
bps>10000 -> None, RateSource impl).

Limits: lane output is only compile/unit checked in a scratch crate, not by a Warsha review stage (review
roles ran on the fake provider); one run, one model; walk.py reads the daemon token from the private
config.toml and the token is not stored here. Raw evidence is under /home/moe/tools/live-r14.
