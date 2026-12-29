#!/bin/sh
# Makes a second "computer" (a network namespace) joined to this one by a
# virtual cable. As root. Safe to run again.
set -e
umount /run/netns/nxb 2>/dev/null || true
rm -f /run/netns/nxb
ip link del nxa0 2>/dev/null || true
ip netns add nxb
ip link add nxa0 type veth peer name nxb0
ip link set nxb0 netns nxb
ip addr add 192.168.77.1/24 dev nxa0
ip link set nxa0 up
ip netns exec nxb sh -c 'ip addr add 192.168.77.2/24 dev nxb0; ip link set nxb0 up; ip link set lo up; ip route add 224.0.0.0/4 dev nxb0'
