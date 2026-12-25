#!/bin/sh
# Renders the raw screenshots from the fictional demo projects (debug build).
# Usage: [ONLY="main filter"] [APP=name] scripts/screenshots.sh [output directory]
# The debug build keeps its settings under its file name; APP picks another one,
# so two checkouts can run at the same time.
set -eu
cd "$(dirname "$0")/.."

out="${1:-target/screenshots}"
demo="$(mktemp -d)/demo"
mkdir -p "$out"
cargo build --quiet
app="${APP:-beads-tasks}"
[ "$app" = beads-tasks ] || cp target/debug/beads-tasks "target/debug/$app"
python3 scripts/demo.py "$demo" >/dev/null 2>&1
projects="$demo/projects"

shot() { # name, what to show, selected task, appearance
    case " ${ONLY:-$1} " in *" $1 "*) ;; *) return 0 ;; esac
    # The debug build keeps its own settings; start every shot from nothing.
    defaults delete "$app" >/dev/null 2>&1 || true
    BEADS_SUPPORT_DIR="$demo/support" BEADS_SNAPSHOT="$out/$1.png" BEADS_SNAPSHOT_SHOW="$2" \
        BEADS_SNAPSHOT_SELECT="$3" BEADS_APPEARANCE="${4:-dark}" \
        perl -e 'alarm shift; exec @ARGV' 60 "target/debug/$app" "$projects/harbor-app" "$projects/harbor-api" "$projects/harbor-web" \
        >/dev/null 2>"$out/$1.log" || { echo "$1 failed"; cat "$out/$1.log"; }
    echo "$out/$1.png"
}

shot overview overview ""
shot overview-light overview "" light
shot overview-detail overview,inspector hb-b1
shot main "" hb-b1
shot light "" hb-b1 light
shot detail inspector hb-b1
shot detail-light inspector hb-b1 light
shot filter filter hb-b1
shot palette palette hb-b1
shot find palette,find hb-b1
shot sprint sprintview hb-b3
shot multi multi,inspector hb-b5
shot compose task hb-b1
shot compose-more task,more hb-b1
shot new-sprint sprint hb-b1
shot activity activity hb-b1
shot question inspector,delete hb-b5
shot done done hb-b1
shot guide guide hb-b1
BEADS_SNAPSHOT_STEP=0 shot settings-general settings hb-b1
BEADS_SNAPSHOT_STEP=1 shot settings-list settings hb-b1
BEADS_SNAPSHOT_STEP=2 shot settings-editing settings hb-b1
BEADS_SNAPSHOT_STEP=3 shot settings-advanced settings hb-b1
if [ "${CHECK_SHEETS:-}" = 1 ]; then
    shot check-panel reveal hb-b1
    shot check-overview overview,walk ""
    shot check-settings settings,check hb-b1
    shot check-palette palette,hover hb-b1
    shot check-commands commands hb-b1
    grep -hE "^(ok|FAIL)" "$out/check-panel.log" "$out/check-overview.log" "$out/check-settings.log" \
        "$out/check-palette.log" "$out/check-commands.log"
    for way in escape cancel command-w; do
        rm -f "$out/exit-$way.sheet.png"
        shot "exit-$way" "task,more,$way" hb-b1
        if [ -e "$out/exit-$way.sheet.png" ]; then echo "FAIL: $way left the sheet open"; else echo "ok: $way closes the sheet"; fi
    done
fi
defaults delete "$app" >/dev/null 2>&1 || true
rm -rf "$(dirname "$demo")"
