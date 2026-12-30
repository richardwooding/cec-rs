#!/bin/sh
# Sets up the kernel's vivid test driver as a CEC test bench on a Linux host:
# one virtual HDMI input (its CEC adapter acts as the TV, 0.0.0.0) wired to
# one HDMI output (the playback side, 1.0.0.0). Then prints the variables
# the integration tests read, as shell `export` lines:
#
#   eval "$(sudo scripts/vivid-setup.sh)"
#   cargo test --all-features --lib vivid -- --test-threads=1
#
# Needs root (modprobe, v4l2-ctl on the node), the vivid module (on Ubuntu:
# linux-modules-extra-$(uname -r)) built with CONFIG_VIDEO_VIVID_CEC, and
# v4l-utils (cec-ctl, v4l2-ctl). Messages go to stderr.
#
# Environment:
#   VIVID_INSTANCE  which vivid instance to use if vivid is already loaded
#                   (default 000)
#   VIVID_CHMOD=1   also make the three device nodes world read/writable,
#                   so the tests can run as a normal user (they are virtual
#                   devices)
set -eu

inst=${VIVID_INSTANCE:-000}

say() { echo "vivid-setup: $*" >&2; }
die() { say "$*"; exit 1; }

command -v cec-ctl >/dev/null || die "cec-ctl not found: install v4l-utils"
command -v v4l2-ctl >/dev/null || die "v4l2-ctl not found: install v4l-utils"

if [ -d /sys/module/vivid ]; then
	say "vivid is already loaded; using instance $inst as configured"
	say "(to start over: rmmod vivid, then rerun this script)"
else
	# input_types: 2 bits per input, 3 = HDMI. output_types: 1 bit per
	# output, 1 = HDMI.
	modprobe vivid n_devs=1 num_inputs=1 input_types=3 num_outputs=1 output_types=1
	command -v udevadm >/dev/null && udevadm settle || sleep 1
fi

# The two CEC adapters of the instance, by adapter name.
tv= playback=
for d in /dev/cec*; do
	[ -e "$d" ] || continue
	case $(cec-ctl -d "$d" 2>/dev/null | sed -n 's/.*Adapter Name *: *//p') in
	"vivid-$inst-vid-cap0") tv=$d ;;
	"vivid-$inst-vid-out0") playback=$d ;;
	esac
done
[ -n "$tv" ] || die "no CEC adapter vivid-$inst-vid-cap0 (is CONFIG_VIDEO_VIVID_CEC enabled?)"
[ -n "$playback" ] || die "no CEC adapter vivid-$inst-vid-out0 (load vivid with an HDMI output)"

# The capture node of the HDMI input, whose is_connected_to control does
# the hotplug.
video=
for v in /sys/class/video4linux/video*; do
	if [ "$(cat "$v/name")" = "vivid-$inst-vid-cap" ]; then
		video=/dev/$(basename "$v")
		break
	fi
done
[ -n "$video" ] || die "no video node vivid-$inst-vid-cap"

ctrls=$(v4l2-ctl -d "$video" -L)
ctrl=$(echo "$ctrls" | awk '/_is_connected_to / { print $1; exit }')
connect=
if [ -n "$ctrl" ]; then
	ctrl_id=$(echo "$ctrls" | awk -v c="$ctrl" '$1 == c { print $2; exit }')
	# Menu entries follow the control: "4: Output HDMI 000-0".
	connect=$(echo "$ctrls" | awk -v c="$ctrl" -v o="Output HDMI $inst-0" '
		$1 == c { inmenu = 1; next }
		inmenu && /^[[:space:]]+[0-9]+: / {
			line = $0; sub(/^[[:space:]]+/, "", line)
			n = line; sub(/:.*/, "", n); sub(/^[0-9]+: /, "", line)
			if (line == o) { print n; exit }
			next
		}
		inmenu { exit }')
	[ -n "$connect" ] || die "$video: no menu entry \"Output HDMI $inst-0\" in $ctrl"
	v4l2-ctl -d "$video" -c "$ctrl=$connect"
	say "$video: $ctrl ($ctrl_id) = $connect (connected)"
else
	# Older kernels have no is_connected_to controls: no hotplug tests.
	say "$video: no is_connected_to control; hotplug tests will be skipped"
fi

if [ "${VIVID_CHMOD:-}" = 1 ]; then
	chmod a+rw "$tv" "$playback" "$video"
fi

say "TV $tv, playback $playback"
echo "export CEC_TEST_TV=$tv"
echo "export CEC_TEST_PLAYBACK=$playback"
if [ -n "$connect" ]; then
	echo "export CEC_TEST_VIDEO=$video"
	echo "export CEC_TEST_CONNECT=$connect"
	echo "export CEC_TEST_CTRL=$ctrl_id"
fi
