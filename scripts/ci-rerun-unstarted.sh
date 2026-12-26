#!/bin/sh
# Re-run the jobs of a workflow run that never got a runner.
#
#   ci-rerun-unstarted.sh <run-id>
#
# GitHub cancels a hosted job that no machine picks up within about 15
# minutes, which macOS jobs often hit (actions/runner-images#15291). Such a
# job says nothing about the code. This re-runs it, waits for the new attempt
# and looks again, up to MAX_ATTEMPTS attempts in all (default 5).
#
# It waits here instead of counting on a new `workflow_run` event, because
# events caused by GITHUB_TOKEN are not documented to start workflows.
#
# It leaves the run alone when:
#   - a job failed or was cancelled for any other reason, so a red test is
#     never retried until it passes. A job with "advisory" in its name does
#     not count;
#   - it belongs to a pull request that is closed or has a newer head. That
#     re-run would share the newer run's concurrency group and cancel it;
#   - LATEST_ONLY=true and the same workflow has a newer run for the same
#     branch and event. A repository whose main runs cancel each other needs
#     it; greenlift's do not, since a release wants each commit's own run.
#
# Exit 0 when there is nothing (more) to do, also when the attempts ran out:
# the run itself is already red. Exit 1 when GitHub could not be read or
# refused the re-run.
set -eu

run=${1:?usage: ci-rerun-unstarted.sh <run-id>}
repo=${GITHUB_REPOSITORY:?}
max=${MAX_ATTEMPTS:-5}
poll=${POLL_SECONDS:-60}
latest_only=${LATEST_ONLY:-false}
unstarted_message='not acquired by Runner'

say() { echo "ci-rerun-unstarted: $*"; }

# Reads fail now and then over a wait of hours: three tries each.
api() {
  try=1
  while ! gh api "$@"; do
    [ "$try" -lt 3 ] || return 1
    try=$((try + 1))
    sleep "$poll"
  done
}

superseded() {
  if [ "$latest_only" = true ]; then
    newest=$(api "repos/$repo/actions/workflows/$workflow/runs?per_page=1&event=$event&branch=$branch" \
      --jq '.workflow_runs[0].id // "none"')
    [ "$newest" = "$run" ] || return 0
  fi
  [ "$event" = pull_request ] || return 1
  head=$(api -X GET "repos/$repo/pulls" -f state=open -f "head=$owner:$branch" \
    --jq '.[0].head.sha // "none"')
  [ "$head" != "$sha" ]
}

# Sets `unstarted` and `other` to the names of the jobs that did not pass.
sort_jobs() {
  unstarted=
  other=
  jobs=$(api "repos/$repo/actions/runs/$run/jobs?per_page=100" --jq '
    .jobs[] | select(.conclusion | IN("success", "skipped", "neutral") | not)
    | "\(.id) \(.conclusion) \(.steps | length) \(.name)"')
  while read -r id conclusion steps name; do
    [ -n "$id" ] || continue
    if [ "$conclusion" = cancelled ] && [ "$steps" = 0 ]; then
      notes=$(api "repos/$repo/check-runs/$id/annotations" --jq '.[].message')
      case $notes in
        *"$unstarted_message"*) unstarted="$unstarted [$name]"; continue ;;
      esac
    fi
    case $name in
      *advisory*) ;;
      *) other="$other [$name]" ;;
    esac
  done << EOF
$jobs
EOF
}

while :; do
  info=$(api "repos/$repo/actions/runs/$run" --jq '
    "\(.status) \(.conclusion // "none") \(.run_attempt) \(.workflow_id) \(.event) \(.head_sha) \(.head_repository.owner.login // "none") \(.head_branch)"')
  read -r state conclusion attempt workflow event sha owner branch << EOF
$info
EOF
  if [ "$state" != completed ]; then
    sleep "$poll"
    continue
  fi
  if [ "$conclusion" = success ]; then
    say "run $run passed on attempt $attempt"
    exit 0
  fi
  sort_jobs
  if [ -z "$unstarted" ]; then
    say "every job of run $run got a runner; nothing to re-run"
    exit 0
  fi
  if [ -n "$other" ]; then
    say "left alone, these did not pass for another reason:$other"
    exit 0
  fi
  if superseded; then
    say "left alone, superseded: a newer run exists, or the pull request is closed or has a newer head than $sha"
    exit 0
  fi
  if [ "$attempt" -ge "$max" ]; then
    echo "::warning::no runner after $attempt attempts:$unstarted"
    exit 0
  fi
  say "attempt $attempt got no runner for:$unstarted; re-running"
  gh run rerun "$run" --failed --repo "$repo"
  # The API can still show the finished attempt for a few seconds.
  sleep "$poll"
done
