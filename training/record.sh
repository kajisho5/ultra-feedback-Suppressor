#!/bin/bash
# 音源から候補を書き出し、学習する。使い方: training/record.sh <prepare.py に渡したフォルダ>
set -eu
cd "$(dirname "$0")/.."
data=$1
mkdir -p "$data/seen"
cargo build --release --manifest-path training/record/Cargo.toml
record() { training/record/target/release/record "$data/$1" "$data/seen/$2.bin" "${@:3}"; }
record tr/ loop 1 loop 6 3000
record tr/ wet 2 wet 6 2000
record tr/sm_ mix 3 wet 8 800
record tr/ss_ part 4 wet 8 600
record tr/sm_ mixloop 5 loop 6 400
record tr-full/mix_ fmix 13 wet 8 900
record tr-full/part_ fpart 14 wet 8 900
record tr-full/mix_ fmixloop 15 loop 6 500
record te/ test-loop 91 loop 6 400
record te/ test-wet 92 wet 6 400
record te-full/ test-full 93 wet 8 120
python3 training/fit.py "$data/seen" loop,wet,mix,part,mixloop,fmix,fpart,fmixloop test-loop,test-wet,test-full
