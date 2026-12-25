#!/usr/bin/env bash
# Functional test suite for Fust OS CLI tools:
#   ujust-picker, fust-just, fust-edit, fust-cli
# Builds nothing. Takes the bin directory as $1. Exits non-zero on any failure.
set -uo pipefail

if [[ $# -lt 1 ]]; then
    echo "Usage: $0 <bin_dir>" >&2
    exit 2
fi

BIN_DIR="$1"
if [[ ! -d "$BIN_DIR" ]]; then
    echo "error: bin_dir does not exist: $BIN_DIR" >&2
    exit 2
fi

for tool in ujust-picker fust-just fust-edit fust-cli; do
    if [[ ! -x "$BIN_DIR/$tool" ]]; then
        echo "error: missing executable $BIN_DIR/$tool" >&2
        exit 2
    fi
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"

TMP_ROOT="$(mktemp -d)"
trap 'rm -rf "$TMP_ROOT"' EXIT

PASS=0
FAIL=0

pass() {
    PASS=$((PASS + 1))
    echo "  PASS: $1"
}

fail() {
    FAIL=$((FAIL + 1))
    echo "  FAIL: $1" >&2
}

assert_eq() {
    local actual="$1" expected="$2" msg="$3"
    if [[ "$actual" == "$expected" ]]; then
        pass "$msg"
    else
        fail "$msg (expected '$expected', got '$actual')"
    fi
}

assert_contains() {
    local haystack="$1" needle="$2" msg="$3"
    if [[ "$haystack" == *"$needle"* ]]; then
        pass "$msg"
    else
        fail "$msg (missing '$needle' in '$haystack')"
    fi
}

assert_not_contains() {
    local haystack="$1" needle="$2" msg="$3"
    if [[ "$haystack" != *"$needle"* ]]; then
        pass "$msg"
    else
        fail "$msg (unexpected '$needle' in '$haystack')"
    fi
}

assert_nonempty() {
    local val="$1" msg="$2"
    if [[ -n "$val" ]]; then
        pass "$msg"
    else
        fail "$msg (expected non-empty)"
    fi
}

# ============================================================================
# 1. ujust-picker tests
# ============================================================================
echo "==> Testing ujust-picker..."

PICKER="$BIN_DIR/ujust-picker"
out="$("$PICKER" --help 2>&1)"
rc=$?
assert_eq "$rc" "0" "ujust-picker --help exits 0"
assert_contains "$out" "ujust-picker" "ujust-picker --help mentions tool name"

# Sandbox with ~/.justfile and fake ujust + mock kdialog/zenity
UP_SANDBOX="$TMP_ROOT/picker"
mkdir -p "$UP_SANDBOX/home" "$UP_SANDBOX/justdir" "$UP_SANDBOX/bin_none" "$UP_SANDBOX/bin_kdialog" "$UP_SANDBOX/bin_zenity"

cat > "$UP_SANDBOX/home/.justfile" <<'EOF'
# Public recipe
hello:
    @echo "hello from user justfile"

[private]
secret-recipe:
    @echo "secret"

_hidden:
    @echo "hidden"
EOF

cat > "$UP_SANDBOX/justdir/10-test.just" <<'EOF'
[group("system")]
sys-info ACTION="":
    @echo "sys-info {{ ACTION }}"
EOF

# Fake ujust that logs invocation
cat > "$UP_SANDBOX/bin_none/ujust" <<'EOF'
#!/usr/bin/env bash
if [[ "$1" == "fail-recipe" ]]; then
    echo "ujust: failed recipe" >&2
    exit 42
fi
echo "UJUST_RAN:$*"
exit 0
EOF
chmod +x "$UP_SANDBOX/bin_none/ujust"
cp "$UP_SANDBOX/bin_none/ujust" "$UP_SANDBOX/bin_kdialog/ujust"
cp "$UP_SANDBOX/bin_none/ujust" "$UP_SANDBOX/bin_zenity/ujust"

# Mock kdialog
cat > "$UP_SANDBOX/bin_kdialog/kdialog" <<'EOF'
#!/usr/bin/env bash
if [[ "${MOCK_KDIALOG_CANCEL:-0}" == "1" ]]; then
    exit 1
fi
echo "sys-info"
exit 0
EOF
chmod +x "$UP_SANDBOX/bin_kdialog/kdialog"

# Mock zenity
cat > "$UP_SANDBOX/bin_zenity/zenity" <<'EOF'
#!/usr/bin/env bash
if [[ "${MOCK_ZENITY_CANCEL:-0}" == "1" ]]; then
    exit 1
fi
echo "hello"
exit 0
EOF
chmod +x "$UP_SANDBOX/bin_zenity/zenity"

# --list
list_out="$(HOME="$UP_SANDBOX/home" FUST_JUST_DIR="$UP_SANDBOX/justdir" "$PICKER" --list 2>&1)"
rc=$?
assert_eq "$rc" "0" "ujust-picker --list exits 0"
assert_contains "$list_out" "sys-info" "ujust-picker --list includes sys-info"
assert_contains "$list_out" "hello" "ujust-picker --list includes hello"
assert_not_contains "$list_out" "secret-recipe" "ujust-picker --list hides [private]"
assert_not_contains "$list_out" "_hidden" "ujust-picker --list hides _-prefixed"

# Direct recipe execution (success & error propagation)
run_out="$(HOME="$UP_SANDBOX/home" FUST_JUST_DIR="$UP_SANDBOX/justdir" PATH="$UP_SANDBOX/bin_none:$PATH" "$PICKER" hello 2>&1)"
rc=$?
assert_eq "$rc" "0" "ujust-picker <recipe> exits 0 on success"
assert_contains "$run_out" "UJUST_RAN:hello" "ujust-picker <recipe> calls ujust"

err_out="$(HOME="$UP_SANDBOX/home" FUST_JUST_DIR="$UP_SANDBOX/justdir" PATH="$UP_SANDBOX/bin_none:$PATH" "$PICKER" fail-recipe 2>&1)"
rc=$?
assert_eq "$rc" "42" "ujust-picker <recipe> propagates non-zero exit code"
assert_contains "$err_out" "failed recipe" "ujust-picker <recipe> preserves stderr"

# No recipes found -> exit 1 + stderr
empty_err="$(HOME="$TMP_ROOT/empty_home" FUST_JUST_DIR="$TMP_ROOT/missing_justdir" "$PICKER" 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "ujust-picker exits 1 when no recipes exist"
assert_nonempty "$empty_err" "ujust-picker writes error to stderr when no recipes exist"

# WAYLAND_DISPLAY set, NO wofi/kdialog/zenity -> must NOT fail, falls back to terminal menu
term_out="$(printf '1\n' | env -i HOME="$UP_SANDBOX/home" FUST_JUST_DIR="$UP_SANDBOX/justdir" WAYLAND_DISPLAY="wayland-0" PATH="$UP_SANDBOX/bin_none:/usr/bin:/bin" "$PICKER" 2>&1)"
rc=$?
assert_eq "$rc" "0" "ujust-picker with WAYLAND_DISPLAY and missing GUI pickers falls back to terminal menu (exit 0)"
assert_contains "$term_out" "=== Bazzite ujust-picker ===" "ujust-picker terminal menu header shown"
assert_contains "$term_out" "UJUST_RAN:sys-info" "ujust-picker terminal menu runs selected recipe"

# WAYLAND_DISPLAY set + mock kdialog -> uses kdialog
kd_out="$(env -i HOME="$UP_SANDBOX/home" FUST_JUST_DIR="$UP_SANDBOX/justdir" WAYLAND_DISPLAY="wayland-0" PATH="$UP_SANDBOX/bin_kdialog:/usr/bin:/bin" "$PICKER" 2>&1)"
rc=$?
assert_eq "$rc" "0" "ujust-picker with kdialog exits 0"
assert_contains "$kd_out" "UJUST_RAN:sys-info" "ujust-picker runs recipe chosen by kdialog"

# kdialog cancel -> exit 0 without running ujust
kd_cancel_out="$(env -i HOME="$UP_SANDBOX/home" FUST_JUST_DIR="$UP_SANDBOX/justdir" WAYLAND_DISPLAY="wayland-0" MOCK_KDIALOG_CANCEL=1 PATH="$UP_SANDBOX/bin_kdialog:/usr/bin:/bin" "$PICKER" 2>&1)"
rc=$?
assert_eq "$rc" "0" "ujust-picker exits 0 on kdialog cancel"
assert_not_contains "$kd_cancel_out" "UJUST_RAN" "ujust-picker does not run ujust on kdialog cancel"

# DISPLAY set + mock zenity (no kdialog) -> uses zenity
zen_out="$(env -i HOME="$UP_SANDBOX/home" FUST_JUST_DIR="$UP_SANDBOX/justdir" DISPLAY=":0" PATH="$UP_SANDBOX/bin_zenity:/usr/bin:/bin" "$PICKER" 2>&1)"
rc=$?
assert_eq "$rc" "0" "ujust-picker with zenity exits 0"
assert_contains "$zen_out" "UJUST_RAN:hello" "ujust-picker runs recipe chosen by zenity"

# ============================================================================
# 2. fust-just tests
# ============================================================================
echo "==> Testing fust-just..."

FJUST="$BIN_DIR/fust-just"
out="$("$FJUST" --help 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just --help exits 0"
assert_contains "$out" "fust-just" "fust-just --help mentions fust-just"

ver="$("$FJUST" --version 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just --version exits 0"
assert_contains "$ver" "just" "fust-just --version outputs version"

JUST_SB="$TMP_ROOT/just_sb"
mkdir -p "$JUST_SB"

cat > "$JUST_SB/sub.just" <<'EOF'
imported-hello who="Bazzite":
    @echo "imported:{{ who }}"
EOF

cat > "$JUST_SB/Justfile" <<'EOF'
import "sub.just"

greeting := "hi"
bt := `echo backtick_ok`

alias g := greet

[private]
secret:
    @echo "no"

[group("demo")]
greet name="world":
    @echo "{{ greeting }} {{ name }} {{ bt }}"

[positional-arguments]
shebang-test arg1="def":
    #!/usr/bin/env bash
    set -euo pipefail
    echo "sb:{{ arg1 }}:$1"

env-test $MY_VAR="env_ok":
    @echo "env:$MY_VAR"

dep-child val="x":
    @echo "dep:{{ val }}"

dep-parent item="y": (dep-child item)
    @echo "parent:{{ item }}"

req-param needed:
    @echo "got:{{ needed }}"

fail-cmd:
    @false
EOF

j_list="$("$FJUST" -f "$JUST_SB/Justfile" --list 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just --list exits 0"
assert_contains "$j_list" "greet" "fust-just --list shows public recipe"
assert_contains "$j_list" "imported-hello" "fust-just --list shows imported recipe"
assert_not_contains "$j_list" "secret" "fust-just --list hides [private] recipe"

j_show="$("$FJUST" -f "$JUST_SB/Justfile" --show g 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just --show via alias exits 0"
assert_contains "$j_show" "greet" "fust-just --show resolves alias"

j_show_err="$("$FJUST" -f "$JUST_SB/Justfile" --show nope 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-just --show nonexistent exits 1"
assert_nonempty "$j_show_err" "fust-just --show nonexistent writes to stderr"

# Run recipes
out="$("$FJUST" -f "$JUST_SB/Justfile" greet 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just greet default param exits 0"
assert_eq "$out" "hi world backtick_ok" "fust-just interpolation + default + backtick"

out="$("$FJUST" -f "$JUST_SB/Justfile" g Fust 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just alias + override param exits 0"
assert_eq "$out" "hi Fust backtick_ok" "fust-just alias passes argument"

out="$("$FJUST" -f "$JUST_SB/Justfile" shebang-test alpha 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just shebang recipe with positional-arguments exits 0"
assert_eq "$out" "sb:alpha:alpha" "fust-just shebang + positional arg output"

out="$("$FJUST" -f "$JUST_SB/Justfile" env-test custom_env 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just \$ENV param exits 0"
assert_eq "$out" "env:custom_env" "fust-just exports \$ENV param"

out="$("$FJUST" -f "$JUST_SB/Justfile" dep-parent zzz 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just parameterized dependency exits 0"
assert_contains "$out" "dep:zzz" "fust-just ran dependency with arg"
assert_contains "$out" "parent:zzz" "fust-just ran parent after dependency"

out="$("$FJUST" -f "$JUST_SB/Justfile" imported-hello 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-just imported recipe exits 0"
assert_eq "$out" "imported:Bazzite" "fust-just imported recipe output"

# Error cases
err="$("$FJUST" -f "$JUST_SB/Justfile" req-param 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-just missing required param exits 1"
assert_nonempty "$err" "fust-just missing required param writes stderr"

err="$("$FJUST" -f "$JUST_SB/Justfile" nonexistent 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-just unknown recipe exits 1"
assert_nonempty "$err" "fust-just unknown recipe writes stderr"

"$FJUST" -f "$JUST_SB/Justfile" fail-cmd >/dev/null 2>&1
rc=$?
if [[ "$rc" -ne 0 ]]; then
    pass "fust-just failing recipe exits non-zero ($rc)"
else
    fail "fust-just failing recipe should exit non-zero"
fi

# Parse ALL Bazzite .just files in repo
bazzite_just_ok=0
bazzite_just_fail=0
while IFS= read -r jf; do
    if "$FJUST" -f "$jf" --check >/dev/null 2>&1; then
        bazzite_just_ok=$((bazzite_just_ok + 1))
    else
        bazzite_just_fail=$((bazzite_just_fail + 1))
        fail "fust-just --check failed on $jf"
    fi
done < <(find "$REPO_ROOT/fust-os/system_files" -name "*.just" | sort)
if [[ "$bazzite_just_ok" -gt 0 && "$bazzite_just_fail" -eq 0 ]]; then
    pass "fust-just --check parsed all $bazzite_just_ok Bazzite .just files without error"
fi

# ============================================================================
# 3. fust-edit tests
# ============================================================================
echo "==> Testing fust-edit..."

FEDIT="$BIN_DIR/fust-edit"
out="$("$FEDIT" --help 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-edit --help exits 0"
assert_contains "$out" "fust-edit" "fust-edit --help mentions fust-edit"

out="$("$FEDIT" --version 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-edit --version exits 0"
assert_contains "$out" "fust-edit" "fust-edit --version outputs version"

EDIT_FILE="$TMP_ROOT/edit_test.txt"
"$FEDIT" --set "$EDIT_FILE" "line one" >/dev/null 2>&1
rc=$?
assert_eq "$rc" "0" "fust-edit --set exits 0"
assert_eq "$(cat "$EDIT_FILE")" "line one" "fust-edit --set writes content"

"$FEDIT" --append "$EDIT_FILE" "line two" >/dev/null 2>&1
rc=$?
assert_eq "$rc" "0" "fust-edit --append exits 0"
assert_eq "$(wc -l < "$EDIT_FILE")" "2" "fust-edit --append adds second line"

printf 's 1 LINE_ONE\na line three\nd 2\nwq\n' | "$FEDIT" --line "$EDIT_FILE" >/dev/null 2>&1
rc=$?
assert_eq "$rc" "0" "fust-edit --line interactive commands exit 0"
content="$(cat "$EDIT_FILE")"
assert_contains "$content" "LINE_ONE" "fust-edit --line set line 1"
assert_contains "$content" "line three" "fust-edit --line appended line 3"
assert_not_contains "$content" "line two" "fust-edit --line deleted line 2"

# Error cases
err="$("$FEDIT" --set "$EDIT_FILE" 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-edit --set missing text exits 1"
assert_nonempty "$err" "fust-edit --set missing text writes stderr"

err="$("$FEDIT" --set "$TMP_ROOT/no_such_dir/file.txt" "hi" 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-edit --set unwritable path exits 1"
assert_nonempty "$err" "fust-edit --set unwritable path writes stderr"

err="$("$FEDIT" --append "$EDIT_FILE" 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-edit --append missing text exits 1"
assert_nonempty "$err" "fust-edit --append missing text writes stderr"

err="$("$FEDIT" --line 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-edit --line missing file exits 1"
assert_nonempty "$err" "fust-edit --line missing file writes stderr"

# ============================================================================
# 4. fust-cli tests
# ============================================================================
echo "==> Testing fust-cli..."

FCLI="$BIN_DIR/fust-cli"
out="$("$FCLI" --help 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-cli --help exits 0"

CLI_SB="$TMP_ROOT/cli_sb"
mkdir -p "$CLI_SB/sub"
printf 'alpha\nbeta match\ngamma\n' > "$CLI_SB/sample.txt"
printf 'dotfile\n' > "$CLI_SB/.hidden"

# ls
out="$("$FCLI" ls "$CLI_SB" 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-cli ls exits 0"
assert_contains "$out" "sample.txt" "fust-cli ls lists sample.txt"
assert_not_contains "$out" ".hidden" "fust-cli ls hides dotfiles without -a"

out="$("$FCLI" ls -a "$CLI_SB" 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-cli ls -a exits 0"
assert_contains "$out" ".hidden" "fust-cli ls -a shows dotfiles"

err="$("$FCLI" ls "$TMP_ROOT/no_such_dir" 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-cli ls missing path exits 1"
assert_nonempty "$err" "fust-cli ls missing path writes stderr"

# cat
out="$("$FCLI" cat -n "$CLI_SB/sample.txt" 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-cli cat -n exits 0"
assert_contains "$out" "beta match" "fust-cli cat -n prints file content"

err="$("$FCLI" cat "$TMP_ROOT/no_such_file" 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-cli cat missing file exits 1"
assert_nonempty "$err" "fust-cli cat missing file writes stderr"

# find
out="$("$FCLI" find "$CLI_SB" -name "sample" 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-cli find exits 0"
assert_contains "$out" "sample.txt" "fust-cli find locates sample.txt"

err="$("$FCLI" find "$TMP_ROOT/no_such_dir" 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-cli find missing path exits 1"
assert_nonempty "$err" "fust-cli find missing path writes stderr"

# grep
out="$("$FCLI" grep -n "match" "$CLI_SB/sample.txt" 2>&1)"
rc=$?
assert_eq "$rc" "0" "fust-cli grep match exits 0"
assert_contains "$out" "beta match" "fust-cli grep prints matching line"

"$FCLI" grep "no_such_pattern_xyz" "$CLI_SB/sample.txt" >/dev/null 2>&1
rc=$?
assert_eq "$rc" "1" "fust-cli grep no match exits 1"

err="$("$FCLI" grep "x" "$TMP_ROOT/no_such_file" 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "2" "fust-cli grep missing file exits 2"
assert_nonempty "$err" "fust-cli grep missing file writes stderr"

# df
"$FCLI" df >/dev/null 2>&1
rc=$?
assert_eq "$rc" "0" "fust-cli df exits 0"

# unknown subcommand
err="$("$FCLI" badcmd 2>&1 >/dev/null)"
rc=$?
assert_eq "$rc" "1" "fust-cli unknown subcommand exits 1"
assert_nonempty "$err" "fust-cli unknown subcommand writes stderr"

echo ""
echo "Summary: $PASS passed, $FAIL failed"
if [[ "$FAIL" -ne 0 ]]; then
    exit 1
fi
exit 0
