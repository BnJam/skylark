#!/usr/bin/env bats
# Tests for: doctor

load helpers

@test "doctor: runs and emits doctor.check lines" {
    run "$SKYLARK" doctor
    [ "$status" -eq 0 ]
    valid_ndjson "$output"
    has_type "$output" "doctor.check"
}

@test "doctor: doctor.summary precedes the final meta line" {
    run "$SKYLARK" doctor
    [ "$status" -eq 0 ]
    local types
    types=$(echo "$output" | grep -v '^$' | tail -2 | jq -r '.type' | tr '\n' ' ')
    [ "$types" = "doctor.summary meta " ]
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
