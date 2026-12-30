#!/bin/sh
# Runs the vivid integration tests in a Linux container with the CEC (and
# optionally video) device nodes passed through. Works with podman (default)
# or docker, e.g. on macOS against a podman machine VM that has vivid loaded.
#
#   CEC_TEST_TV=/dev/cec0 CEC_TEST_PLAYBACK=/dev/cec1 \
#   CEC_TEST_VIDEO=/dev/video0 CEC_TEST_CONNECT=4 scripts/test-vivid.sh
#
# Extra arguments go to `cargo test` (before `--`), e.g. --all-features.
#
# Environment:
#   CEC_TEST_TV, CEC_TEST_PLAYBACK  device nodes of the HDMI input (TV) and
#                                   output (playback) adapters (required)
#   CEC_TEST_VIDEO, CEC_TEST_CONNECT  capture node of the input and the
#                                   menu value that connects the output, for
#                                   the hotplug tests (optional)
#   CEC_TEST_CTRL                   id of the is_connected_to control
#                                   (default 0x00f0f071)
#   CONTAINER                       podman (default) or docker
#   IMAGE                           default rust:1
#   PLATFORM                        e.g. linux/arm64 (default: the engine's)
set -eu

: "${CEC_TEST_TV:?set CEC_TEST_TV (see scripts/vivid-setup.sh)}"
: "${CEC_TEST_PLAYBACK:?set CEC_TEST_PLAYBACK}"
CONTAINER=${CONTAINER:-podman}
IMAGE=${IMAGE:-rust:1}

src=$(cd "$(dirname "$0")/.." && pwd)

set -- --lib "$@" -- vivid --test-threads=1 --nocapture
devices="--device $CEC_TEST_TV --device $CEC_TEST_PLAYBACK"
envs="-e CEC_TEST_TV=$CEC_TEST_TV -e CEC_TEST_PLAYBACK=$CEC_TEST_PLAYBACK"
if [ -n "${CEC_TEST_VIDEO:-}" ]; then
	devices="$devices --device $CEC_TEST_VIDEO"
	envs="$envs -e CEC_TEST_VIDEO=$CEC_TEST_VIDEO -e CEC_TEST_CONNECT=${CEC_TEST_CONNECT:?set CEC_TEST_CONNECT with CEC_TEST_VIDEO}"
fi
if [ -n "${CEC_TEST_CTRL:-}" ]; then
	envs="$envs -e CEC_TEST_CTRL=$CEC_TEST_CTRL"
fi
platform=
if [ -n "${PLATFORM:-}" ]; then
	platform="--platform $PLATFORM"
fi

# Named volumes keep the registry and the Linux build out of the host's
# target/ and make reruns fast. label=disable: SELinux would otherwise deny
# the container access to the device nodes.
# shellcheck disable=SC2086
exec "$CONTAINER" run --rm $platform $devices $envs \
	--security-opt label=disable \
	-v "$src:/src" -w /src \
	-v cec-rs-cargo-registry:/usr/local/cargo/registry \
	-v cec-rs-target:/target -e CARGO_TARGET_DIR=/target \
	"$IMAGE" cargo test "$@"
