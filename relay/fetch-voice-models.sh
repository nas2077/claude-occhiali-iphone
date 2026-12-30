#!/usr/bin/env bash
# Fetches the two models the relay uses to tell speech from noise and one voice from another. They run on this
# machine's processor (see voices.mjs) and are kept outside the repository. Each file is checked against the
# sum recorded here, so a later run verifies what is already there and downloads only what is missing or wrong.
#
#   silero_vad.onnx                          Silero VAD, MIT licence, 0.6 MB
#   wespeaker_en_voxceleb_resnet34_LM.onnx   WeSpeaker ResNet34-LM speaker embedding (256 numbers a voice), trained
#                                            on VoxCeleb2, model CC BY 4.0 (WeSpeaker's code is Apache-2.0), 25 MB
set -euo pipefail

dir="${GLASSES_VOICE_MODELS:-$HOME/.local/share/glasses-relay/models}"
base="https://github.com/k2-fsa/sherpa-onnx/releases/download"
models=(
  "silero_vad.onnx asr-models 9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6"
  "wespeaker_en_voxceleb_resnet34_LM.onnx speaker-recongition-models ce2c5db3fb2c438f1d58de35577c951bc27ea0d41ef74968de4a480a1a59e39b"
)

mkdir -p "$dir"
chmod 700 "$dir"
for model in "${models[@]}"; do
  read -r name release want <<<"$model"
  file="$dir/$name"
  if [[ -f "$file" ]] && [[ "$(sha256sum "$file" | cut -d' ' -f1)" == "$want" ]]; then
    echo "ok       $want  $name"
    continue
  fi
  curl --fail --location --silent --show-error --output "$file.part" "$base/$release/$name"
  got="$(sha256sum "$file.part" | cut -d' ' -f1)"
  if [[ "$got" != "$want" ]]; then
    rm -f "$file.part"
    echo "MISMATCH $got  $name (wanted $want)" >&2
    exit 1
  fi
  mv "$file.part" "$file"
  echo "fetched  $got  $name"
done
