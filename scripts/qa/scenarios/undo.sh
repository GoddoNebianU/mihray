#!/usr/bin/env bash
# App-wide undo/redo GUI QA (SC1-SC7).
#
# Drives the real GUI in the private nested KWin session, then asserts the
# persisted project.json / pattern MIDI through mihray-cli. Every scenario
# prints an explicit [undo] SCn ... PASS line; the evidence is also mirrored to
# $OUTDIR/undo.log because the harness only echoes [qa]/[inner]/PASS: lines.
set -euo pipefail

OUTDIR="${1:?usage: undo.sh <artifact-dir>}"
# shellcheck disable=SC1090
source "$OUTDIR/state.env"
SHOT="bash $QA_DIR/shot.sh"
X="python3 $QA_DIR/xin.py"
REPO_ROOT="$(cd "$QA_DIR/../.." && pwd)"
CLI="$REPO_ROOT/target/debug/mihray-cli"
EVIDENCE="$OUTDIR/undo.log"
: >"$EVIDENCE"

pass() {
    local msg="[undo] $*"
    echo "$msg"
    printf '%s\n' "$msg" >>"$EVIDENCE"
}

die() {
    local msg="[undo] FAIL: $*"
    echo "$msg" >&2
    printf '%s\n' "$msg" >>"$EVIDENCE"
    echo "FAIL: undo: $*" >&2
    exit 1
}

# py <label> <python-code> [extra argv...]  (argv[1] is always $PROJECT)
py_on() {
    local label="$1" path="$2" code="$3"
    shift 3
    python3 -c "$code" "$path" "$@" || die "$label"
}
py() {
    local label="$1" code="$2"
    shift 2
    py_on "$label" "$PROJECT" "$code" "$@"
}

note_count() {
    local json
    json=$("$CLI" -p "$PROJECT" notes get --pattern verse) ||
        die "notes get --pattern verse failed"
    python3 -c 'import json,sys; print(json.load(sys.stdin)["note_count"])' <<<"$json" ||
        die "notes get returned invalid JSON"
}

sleep 1
$X click 25 57
sleep 0.3
$SHOT "$OUTDIR/00-start.png" "$OUTDIR/state.env"

# ---------------------------------------------------------------------------
# SC4a: empty-history undo is a no-op (run before any mutation).
# ---------------------------------------------------------------------------
cp "$PROJECT" "$OUTDIR/sc4a-before-undo.json"
$X hotkey ctrl+z
sleep 0.4
$SHOT "$OUTDIR/01-empty-history-noop.png" "$OUTDIR/state.env"
cmp -s "$PROJECT" "$OUTDIR/sc4a-before-undo.json" ||
    die "SC4a: ctrl+z with empty history changed project.json"
kill -0 "$APP_PID" || die "SC4a: app is not alive after empty-history ctrl+z"
pass "SC4a empty-history ctrl+z is a byte-identical no-op; app alive (pid $APP_PID)"

# ---------------------------------------------------------------------------
# SC1: playlist clip move undo/redo.
# ---------------------------------------------------------------------------
$X drag 560 144 660 144
sleep 0.8
$SHOT "$OUTDIR/02-clip-dragged.png" "$OUTDIR/state.env"
DRAGGED_START=$(py "SC1: clip drag did not persist start > 2.0" \
    'import json,sys
p = json.load(open(sys.argv[1]))
s = p["tracks"][0]["clips"][0]["start"]
assert s > 2.0, s
print(s)')
pass "SC1 after drag: tracks[0].clips[0].start=$DRAGGED_START (> 2.0)"

$X hotkey ctrl+z
sleep 0.6
$SHOT "$OUTDIR/03-clip-undo.png" "$OUTDIR/state.env"
py "SC1: ctrl+z did not restore clip start 0.0" \
    'import json,sys
s = json.load(open(sys.argv[1]))["tracks"][0]["clips"][0]["start"]
assert abs(s - 0.0) < 1e-9, s'
pass "SC1 after ctrl+z: tracks[0].clips[0].start == 0.0"

$X hotkey ctrl+y
sleep 0.6
$SHOT "$OUTDIR/04-clip-redo.png" "$OUTDIR/state.env"
py "SC1: ctrl+y did not restore the dragged clip start" \
    'import json,sys
s = json.load(open(sys.argv[1]))["tracks"][0]["clips"][0]["start"]
e = float(sys.argv[2])
assert abs(s - e) < 1e-9, (s, e)' "$DRAGGED_START"
pass "SC1 after ctrl+y: tracks[0].clips[0].start == $DRAGGED_START"

$X hotkey ctrl+z
sleep 0.4
$SHOT "$OUTDIR/05-clip-reset.png" "$OUTDIR/state.env"
py "SC1: reset ctrl+z did not restore clip start 0.0" \
    'import json,sys
s = json.load(open(sys.argv[1]))["tracks"][0]["clips"][0]["start"]
assert abs(s - 0.0) < 1e-9, s'
pass "SC1 reset: tracks[0].clips[0].start == 0.0"
pass "SC1 PASS: playlist clip move undo/redo (drag=$DRAGGED_START, undo=0.0, redo=$DRAGGED_START, reset=0.0)"

# ---------------------------------------------------------------------------
# SC2: track delete undo restores clips.
# ---------------------------------------------------------------------------
$X click 400 144
sleep 0.3
$SHOT "$OUTDIR/06-track-selected.png" "$OUTDIR/state.env"
$X click 245 10
sleep 0.4
$SHOT "$OUTDIR/07-track-menu.png" "$OUTDIR/state.env"
$X click 280 79
sleep 0.8
$SHOT "$OUTDIR/08-track-deleted.png" "$OUTDIR/state.env"
py "SC2: Track > Delete Selected Track did not leave exactly 1 track" \
    'import json,sys
n = len(json.load(open(sys.argv[1]))["tracks"])
assert n == 1, n'
pass "SC2 after Track > Delete Selected Track: len(tracks) == 1"

$X hotkey ctrl+z
sleep 0.6
$SHOT "$OUTDIR/09-track-undo.png" "$OUTDIR/state.env"
py "SC2: undo did not restore 2 tracks with clip start 0.0" \
    'import json,sys
p = json.load(open(sys.argv[1]))
assert len(p["tracks"]) == 2, len(p["tracks"])
s = p["tracks"][0]["clips"][0]["start"]
assert abs(s - 0.0) < 1e-9, s'
pass "SC2 after ctrl+z: len(tracks) == 2 and tracks[0].clips[0].start == 0.0"

$X hotkey ctrl+y
sleep 0.6
$SHOT "$OUTDIR/10-track-redo.png" "$OUTDIR/state.env"
py "SC2: redo did not delete the track again" \
    'import json,sys
n = len(json.load(open(sys.argv[1]))["tracks"])
assert n == 1, n'
pass "SC2 after ctrl+y: len(tracks) == 1"

$X hotkey ctrl+z
sleep 0.6
$SHOT "$OUTDIR/11-track-restored.png" "$OUTDIR/state.env"
py "SC2: final undo did not restore 2 tracks" \
    'import json,sys
n = len(json.load(open(sys.argv[1]))["tracks"])
assert n == 2, n'
pass "SC2 final undo: len(tracks) == 2"
pass "SC2 PASS: track delete undo restores the lane and its clip (delete=1 track, undo=2, redo=1, undo=2)"

# ---------------------------------------------------------------------------
# SC3: one continuous BPM drag is exactly one undo step.
# ---------------------------------------------------------------------------
$X drag 455 33 535 33
sleep 0.8
$SHOT "$OUTDIR/12-bpm-dragged.png" "$OUTDIR/state.env"
BPM_DRAGGED=$(py "SC3: BPM drag did not change bpm" \
    'import json,sys
b = json.load(open(sys.argv[1]))["bpm"]
assert b != 120.0, b
print(b)')
pass "SC3 after BPM drag: bpm=$BPM_DRAGGED (!= 120.0)"

$X hotkey ctrl+z
sleep 0.6
$SHOT "$OUTDIR/13-bpm-undo.png" "$OUTDIR/state.env"
py "SC3: ONE ctrl+z did not restore bpm 120.0" \
    'import json,sys
b = json.load(open(sys.argv[1]))["bpm"]
assert b == 120.0, b'
pass "SC3 after ONE ctrl+z: bpm == 120.0 (the whole drag was a single step)"

$X hotkey ctrl+y
sleep 0.6
$SHOT "$OUTDIR/14-bpm-redo.png" "$OUTDIR/state.env"
py "SC3: ctrl+y did not restore the dragged bpm" \
    'import json,sys
b = json.load(open(sys.argv[1]))["bpm"]
e = float(sys.argv[2])
assert abs(b - e) < 1e-9, (b, e)' "$BPM_DRAGGED"
pass "SC3 after ctrl+y: bpm == $BPM_DRAGGED"

$X hotkey ctrl+z
sleep 0.4
$SHOT "$OUTDIR/15-bpm-reset.png" "$OUTDIR/state.env"
py "SC3: reset ctrl+z did not restore bpm 120.0" \
    'import json,sys
b = json.load(open(sys.argv[1]))["bpm"]
assert b == 120.0, b'
pass "SC3 reset: bpm == 120.0"
pass "SC3 PASS: one continuous BPM drag = exactly one undo step (drag=$BPM_DRAGGED, undo=120.0, redo=$BPM_DRAGGED, reset=120.0)"

# ---------------------------------------------------------------------------
# SC4b: a new project action invalidates redo.
# ---------------------------------------------------------------------------
$X click 357 33
sleep 0.6
$SHOT "$OUTDIR/16-loop-toggled.png" "$OUTDIR/state.env"
py "SC4b: Loop checkbox did not toggle on" \
    'import json,sys
assert json.load(open(sys.argv[1]))["loop_playback"] is True'
pass "SC4b Loop checkbox toggled on (new project action recorded)"

cp "$PROJECT" "$OUTDIR/sc4b-after-loop-toggle.json"
BPM_BEFORE_REDO=$(py "SC4b: cannot read bpm before invalidated redo" \
    'import json,sys
print(json.load(open(sys.argv[1]))["bpm"])')

$X hotkey ctrl+y
sleep 0.5
$SHOT "$OUTDIR/17-redo-invalidated.png" "$OUTDIR/state.env"
cmp -s "$PROJECT" "$OUTDIR/sc4b-after-loop-toggle.json" ||
    die "SC4b: ctrl+y changed project.json after the Loop toggle invalidated redo"
py "SC4b: bpm changed on the invalidated redo" \
    'import json,sys
b = json.load(open(sys.argv[1]))["bpm"]
e = float(sys.argv[2])
assert abs(b - e) < 1e-9, (b, e)' "$BPM_BEFORE_REDO"
pass "SC4b PASS: Loop toggle cleared redo; the next ctrl+y was a byte-identical no-op (bpm stayed $BPM_BEFORE_REDO)"

# ---------------------------------------------------------------------------
# SC5: piano-roll note undo + external CLI note write = one step each.
# ---------------------------------------------------------------------------
$X dclick 560 144
sleep 0.8
$SHOT "$OUTDIR/18-piano-roll.png" "$OUTDIR/state.env"
N0=$(note_count)
pass "SC5 piano roll open: verse note_count=$N0"

$X click 700 300
sleep 0.5
$SHOT "$OUTDIR/19-note-drawn.png" "$OUTDIR/state.env"
N1=$(note_count)
[[ "$N1" == "$((N0 + 1))" ]] ||
    die "SC5: grid click did not add exactly one note (baseline=$N0, now=$N1)"
pass "SC5 after grid click: note_count $N0 -> $N1 (+1)"

$X hotkey ctrl+z
sleep 0.5
$SHOT "$OUTDIR/20-note-undo.png" "$OUTDIR/state.env"
N2=$(note_count)
[[ "$N2" == "$N0" ]] ||
    die "SC5: ONE ctrl+z did not remove the drawn note (expected $N0, got $N2)"
pass "SC5 after ONE ctrl+z: note_count back to $N2"

"$CLI" -p "$PROJECT" notes add --pattern verse --channel Piano \
    --notes '[{"key":72,"velocity":90,"start":8,"length":1}]' \
    >"$OUTDIR/sc5-cli-add.json" || die "SC5: external CLI notes add failed"
sleep 0.8
$SHOT "$OUTDIR/21-external-note.png" "$OUTDIR/state.env"
N3=$(note_count)
[[ "$N3" == "$((N0 + 1))" ]] ||
    die "SC5: external CLI write was not applied (expected $((N0 + 1)), got $N3)"
pass "SC5 external CLI notes add: note_count $N2 -> $N3 (+1)"

$X hotkey ctrl+z
sleep 0.6
$SHOT "$OUTDIR/22-external-undo.png" "$OUTDIR/state.env"
N4=$(note_count)
[[ "$N4" == "$N0" ]] ||
    die "SC5: ONE ctrl+z did not undo the external CLI write (expected $N0, got $N4)"
pass "SC5 after ONE ctrl+z: note_count back to $N4"
pass "SC5 PASS: piano-roll note edit and external CLI note write each became exactly one undo step (baseline=$N0)"

# ---------------------------------------------------------------------------
# SC6: chronological ordering across the note and project stacks.
# ---------------------------------------------------------------------------
$X click 720 320
sleep 0.5
$SHOT "$OUTDIR/23-order-note.png" "$OUTDIR/state.env"
N_BPM=$(note_count)
[[ "$N_BPM" == "$((N0 + 1))" ]] ||
    die "SC6: second note draw did not increase note_count (expected $((N0 + 1)), got $N_BPM)"
pass "SC6 with roll open: drew one note, note_count=$N_BPM"

BPM_BEFORE=$(py "SC6: cannot read bpm before ordering test" \
    'import json,sys
print(json.load(open(sys.argv[1]))["bpm"])')
$X drag 455 33 535 33
sleep 0.8
$SHOT "$OUTDIR/24-order-bpm.png" "$OUTDIR/state.env"
BPM_AFTER=$(py "SC6: BPM drag did not change bpm" \
    'import json,sys
b = json.load(open(sys.argv[1]))["bpm"]
assert b != float(sys.argv[2]), (b, sys.argv[2])
print(b)' "$BPM_BEFORE")
pass "SC6 BPM drag (project action): bpm $BPM_BEFORE -> $BPM_AFTER"

$X hotkey ctrl+z
sleep 0.6
$SHOT "$OUTDIR/25-order-undo-bpm.png" "$OUTDIR/state.env"
py "SC6: first ctrl+z did not undo the newer BPM step" \
    'import json,sys
b = json.load(open(sys.argv[1]))["bpm"]
assert b == 120.0, b'
N_AFTER_BPM=$(note_count)
[[ "$N_AFTER_BPM" == "$N_BPM" ]] ||
    die "SC6: BPM undo also changed note_count (expected $N_BPM, got $N_AFTER_BPM)"
pass "SC6 after first ctrl+z: bpm == 120.0 and note_count still $N_AFTER_BPM (BPM step undone first)"

$X hotkey ctrl+z
sleep 0.6
$SHOT "$OUTDIR/26-order-undo-note.png" "$OUTDIR/state.env"
N_AFTER_NOTE=$(note_count)
[[ "$N_AFTER_NOTE" == "$((N_BPM - 1))" ]] ||
    die "SC6: second ctrl+z did not undo the note step (expected $((N_BPM - 1)), got $N_AFTER_NOTE)"
pass "SC6 after second ctrl+z: note_count $N_BPM -> $N_AFTER_NOTE (note step undone second)"
pass "SC6 PASS: chronological ordering across note and project stacks (bpm $BPM_BEFORE -> $BPM_AFTER undone first, note $N_BPM -> $N_AFTER_NOTE second)"

# ---------------------------------------------------------------------------
# SC8: an external project.json edit clears the project history.
# ---------------------------------------------------------------------------
$X click 25 57
sleep 0.5
cp "$PROJECT" "$OUTDIR/sc8-before-external.json"
"$CLI" -p "$PROJECT" project set --bpm 130 >"$OUTDIR/sc8-external-set.json" ||
    die "SC8: external project set failed"
sleep 0.8
$SHOT "$OUTDIR/27-external-project.png" "$OUTDIR/state.env"
py "SC8: external project set did not reach the app" \
    'import json,sys
b = json.load(open(sys.argv[1]))["bpm"]
assert b == 130.0, b'
pass "SC8 external project set: bpm == 130.0"

cp "$PROJECT" "$OUTDIR/sc8-before-undo.json"
$X hotkey ctrl+z
sleep 0.5
$SHOT "$OUTDIR/28-external-undo.png" "$OUTDIR/state.env"
cmp -s "$PROJECT" "$OUTDIR/sc8-before-undo.json" ||
    die "SC8: ctrl+z changed project.json after an external project edit"
py "SC8: undo reverted the external project edit" \
    'import json,sys
b = json.load(open(sys.argv[1]))["bpm"]
assert b == 130.0, b'
pass "SC8 PASS: external project.json edit cleared project history; ctrl+z was a no-op (bpm stayed 130.0)"

# ---------------------------------------------------------------------------
# SC7: lifecycle clears history.
# ---------------------------------------------------------------------------
$X click 20 10
sleep 0.3
$X click 47 35
sleep 0.6
$SHOT "$OUTDIR/29-new-dialog.png" "$OUTDIR/state.env"
$X click 480 404
sleep 0.8
$SHOT "$OUTDIR/30-new-project.png" "$OUTDIR/state.env"

NEW="$(dirname "$PROJECT")/new-project.json"
[[ -f "$NEW" ]] || die "SC7: new project file was not created: $NEW"
py_on "SC7: new project is not empty" "$NEW" \
    'import json,sys
p = json.load(open(sys.argv[1]))
assert p.get("version") == 2, p.get("version")
assert p["channels"] == [] and p["patterns"] == [] and p["tracks"] == [], p'
pass "SC7 new project: channels/patterns/tracks == []"

# Clear any lingering text-field focus on the empty playlist before ctrl+z.
$X click 700 300
sleep 0.3
cp "$NEW" "$OUTDIR/sc7-before-undo.json"
$X hotkey ctrl+z
sleep 0.5
$SHOT "$OUTDIR/31-new-after-undo.png" "$OUTDIR/state.env"
cmp -s "$NEW" "$OUTDIR/sc7-before-undo.json" ||
    die "SC7: ctrl+z changed the newly created project file"
py_on "SC7: undo resurrected the previous project state" "$NEW" \
    'import json,sys
p = json.load(open(sys.argv[1]))
assert p["channels"] == [] and p["patterns"] == [] and p["tracks"] == [], p'
pass "SC7 PASS: lifecycle cleared history; ctrl+z did not resurrect the previous project"

pass "PASS"
echo "PASS: undo"
