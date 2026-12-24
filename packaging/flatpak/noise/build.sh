#!/bin/sh
# Builds the noise cancellation:  build.sh <folder with RNNoise 0.1.1> <noise.so to make>
set -e
S="$1/src"
exec "${CC:-cc}" -O2 -fPIC -shared -fvisibility=hidden -ffunction-sections -fdata-sections -fno-asynchronous-unwind-tables -fno-unwind-tables -DNDEBUG -DRNNOISE_BUILD '-DRNNOISE_EXPORT=' \
  -w -I"$1/include" -I"$S" "$(dirname "$0")/noise.c" "$S/denoise.c" "$S/rnn.c" "$S/rnn_data.c" "$S/pitch.c" "$S/celt_lpc.c" "$S/kiss_fft.c" "$S/rnn_reader.c" \
  -Wl,--gc-sections,--as-needed,-z,noseparate-code,-z,defs,-s -lm -o "$2"
