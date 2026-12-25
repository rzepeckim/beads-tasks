#!/bin/sh
# Makes the pictures of the website from the raw and the annotated screenshots.
# Needs cwebp. Run scripts/screenshots.sh and scripts/annotate.swift first.
set -eu
cd "$(dirname "$0")/.."
raw=target/screenshots
site=docs/assets/site
guide=docs/assets/guide
mkdir -p "$site" "$guide"

for name in overview main light detail filter multi sprint activity; do
    cwebp -quiet -q 82 "$raw/$name.png" -o "$site/$name.webp"
done
cwebp -quiet -q 82 docs/assets/palette.png -o "$site/palette.webp"
for name in compose new-sprint; do
    cwebp -quiet -q 88 "$raw/$name.sheet.png" -o "$site/$name.webp"
done

# Crops are given in a picture 2000 points wide, like in annotate.swift.
cut() { # source, name, x, y, width, height, width of the result
    pixels="$(sips -g pixelWidth "$1" | awk '/pixelWidth/ { print $2 }')"
    crop="$(echo "$pixels $3 $4 $5 $6" | awk '{ s = $1 / 2000; printf "%d %d %d %d", $2 * s, $3 * s, $4 * s, $5 * s }')"
    # shellcheck disable=SC2086
    cwebp -quiet -q 86 -crop $crop -resize "$7" 0 "$1" -o "$guide/$2.webp"
}
cut "$raw/overview.png" overview 0 0 2000 1180 1900
cut "$raw/overview.png" overview-phone 384 112 760 560 1000
cut "$raw/main.png" window 0 0 2000 930 1900
cut "$raw/main.png" bar 364 80 1636 182 1700
cut "$raw/main.png" order 364 320 936 344 1700
cut "$raw/main.png" sidebar 0 78 364 532 720
cut "$raw/filter.png" filter 364 205 880 345 1700
cut docs/assets/palette.png palette 480 120 1040 770 1700
cut docs/assets/find.png find 480 120 1040 430 1700
cut "$raw/detail.png" detail 1480 88 520 1124 1020
cut "$raw/multi.png" multi 1480 88 520 280 1020
cut "$raw/activity.png" activity 0 0 2000 800 1700
cwebp -quiet -q 88 -resize 1400 0 docs/assets/question.png -o "$guide/question.webp"
for name in general list editing advanced; do
    cwebp -quiet -q 90 "$raw/settings-$name.png" -o "$guide/settings-$name.webp"
done
