#!/usr/bin/env bats
# Tests for: doctor

load helpers

@test "doctor: runs and emits doctor.check lines" {
    run "$SKYLARK" doctor
    [ "$status" -eq 0 ]
    valid_ndjson "$output"
    has_type "$output" "doctor.check"
}

@test "doctor: final line is doctor.summary" {
    run "$SKYLARK" doctor
    [ "$status" -eq 0 ]
    # Extract the last non-empty line's type
    local last_type
    last_type=$(echo "$output" | grep -v '^$' | tail -1 | jq -r '.type')
    [ "$last_type" = "doctor.summary" ]
}

@test "doctor: honors SKYLARK_GIT and SKYLARK_RG overrides" {
    local git_path rg_path
    git_path=$(command -v git)
    rg_path=$(command -v rg)
    run env SKYLARK_GIT="$git_path" SKYLARK_RG="$rg_path" "$SKYLARK" doctor
    [ "$status" -eq 0 ]
    has_type "$output" "doctor.summary"
}

@test "doctor: reports an invalid tool override" {
    run env SKYLARK_RG="/path/that/does/not/exist/rg" "$SKYLARK" doctor
    [ "$status" -eq 2 ]
    echo "$output" | jq -e 'select(.type == "doctor.check" and .data.name == "rg_available" and .data.status == "fail")' >/dev/null
}
