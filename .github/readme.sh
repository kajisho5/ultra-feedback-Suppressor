#!/bin/bash
# 配布物に入れる説明と、使っている部品のライセンス全文を1つにまとめる。引数はvolundのソースの場所
set -euo pipefail

cat docs/INSTALL.txt
for one in NOTICE LICENSE third_party/clap/LICENSE third_party/vst3/LICENSE.txt third_party/geist/OFL.txt; do
  printf '\n\n==== volund: %s ====\n\n' "$one"
  cat "$1/$one"
done
