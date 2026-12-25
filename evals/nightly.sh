#!/usr/bin/env bash
# The nightly run of the evals (SPEC.md, "Every night"): plays them, compares the report with
# evals/baseline/<model>.json and keeps one GitHub issue open for as long as the results are down.
#
#   EVALS_AGENT  folder of the agent service with its packages installed. Without it, a stand-in
#                plays the scripts against /mcp.
#   EVALS_MODEL  the model; its key is in the environment. Without it, scripted replies.
#   EVALS_K      trials per scenario (default 1 scripted, 3 with a model)
#   EVALS_ALERT  1 to open, update and close the issue with gh.
set -euo pipefail
cd "$(dirname "$0")"

title="Nightly evals: results dropped"
model="${EVALS_MODEL:-scripted}"
rm -rf out/nightly && mkdir -p out/nightly
summary=out/nightly/summary.md

if [ -n "${EVALS_MODEL:-}" ]; then
  options=(--model "$EVALS_MODEL" -k "${EVALS_K:-3}")
else
  options=(--scripted -k "${EVALS_K:-1}")
fi
if [ -n "${EVALS_AGENT:-}" ]; then options+=(-- node "$EVALS_AGENT/src/main.ts"); fi

# The agent under test has no use for the tokens of the job.
evals() { env -u GH_TOKEN -u AGENT_TOKEN cargo run --quiet --locked -p contentera-evals -- "$@"; }

result=0
# The log of this job is public and the agent service is not, so what it prints stays in a file.
evals --out out/nightly "${options[@]}" >"$summary" 2>out/nightly/log || result=$?
report=$(find out/nightly -name '*.json')
if [ -z "$report" ]; then
  printf '# The evals did not run\n\nThe runner ended with code %s.\n' "$result" >"$summary"
  if [ -z "${EVALS_AGENT:-}" ]; then tail -n 20 out/nightly/log; fi
  result=1
elif [ -f "baseline/$model.json" ]; then
  result=0
  evals compare "baseline/$model.json" "$report" >out/nightly/comparison 2>&1 || result=1
  # The comparison is in the summary already, unless there was none.
  cp "${report%.json}.md" "$summary"
  if ! grep -q '^## Results' "$summary"; then
    { printf '\n## Not compared\n\n'; cat out/nightly/comparison; } >>"$summary"
  fi
else
  printf '\nThere is no baseline of %s, so only errors and safety violations count.\n' "$model" >>"$summary"
fi

cat "$summary"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then cat "$summary" >>"$GITHUB_STEP_SUMMARY"; fi

if [ "${EVALS_ALERT:-}" = 1 ]; then
  run="${GITHUB_SERVER_URL:-}/${GITHUB_REPOSITORY:-}/actions/runs/${GITHUB_RUN_ID:-}"
  open=$(gh issue list --state open --author "app/github-actions" --limit 100 --json number,title \
    --jq "map(select(.title == \"$title\"))[0].number // empty")
  # An issue holds 65,536 characters.
  { printf '%s\n\n' "$run"; head -c 60000 "$summary"; } >out/nightly/issue.md
  if [ "$result" != 0 ] && [ -n "$open" ]; then
    gh issue comment "$open" --body-file out/nightly/issue.md
  elif [ "$result" != 0 ]; then
    gh issue create --title "$title" --body-file out/nightly/issue.md
  elif [ -n "$open" ]; then
    gh issue close "$open" --comment "The results are back: $run"
  fi
fi
exit "$result"
