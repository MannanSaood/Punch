# Direct connections first

**Goal, set by the owner on 29 December 2026:** hole punching is what Punch is for. A direct connection is the normal case and has to work outstandingly well. The relay is only the last resort.

**Status: plan and targets approved on 29 December 2026.** N1 to N3 are built on `feat/direct-first`. They only measure: how connections are made has not changed.

## Where we are

### How it works today (read in the code)

1. Both devices meet on Punch's server and pair with the code.
2. The host sends its addresses to the guest, encrypted. **The guest sends only its key, not its addresses.**
3. Iroh connects, over a relay if no address answers at once. It then uses that connection to exchange addresses and punch a direct path.
4. If that works, traffic moves to the direct path. If not, Iroh keeps trying while the relay carries the traffic.

What this means:

- Iroh prefers a direct path and treats a relay as a backup. That part is right.
- **Hole punching between two home networks needs a relay today.** The relay tells each device its public address and carries the messages that time the punch. With `PUNCH_RELAY=disabled`, devices on different networks connect only if one can be reached from outside already.
- **Punch does nothing of its own to get a direct path.** It does not wait for one, explain a failure, or offer "direct only". A file starts moving on whatever path exists first.
- Router port mapping (UPnP, PCP, NAT-PMP) is on, because it is Iroh's default.
- Punch's normal tests run on one computer with relays off, so they say nothing about NAT. The NAT lab covers that.

### What was measured (one PC, one Wi-Fi network, 29 December 2026)

| Check | Result |
|---|---|
| Public IPv4 port | **Changes with the destination.** Iroh reports `mapping_varies_by_dest_ipv4: true`, a "hard" NAT |
| Router port mapping | Not offered (`punch doctor`, two runs); UPnP also failed in an earlier run |
| IPv6 | Works, and the port stays the same |
| Punch transfer between two copies on this PC | Direct, moved from IPv4 to IPv6, file identical |

The last row says nothing about hole punching, because both copies were on the same computer. **A direct connection between two different networks has not been tested yet.**

### What Iroh can do (read in its own tests, version 1.7.0)

| One side | Other side | Direct |
|---|---|---|
| Public address or open NAT | Anything | Yes |
| Normal home router | Normal home router | Yes |
| Normal home router | Hard NAT | **No.** Test switched off: "likely can't without port guessing" |
| Hard NAT | Hard NAT | **No** |

These tests use simulated networks. Iroh's documentation says about 9 in 10 networks allow a direct connection, without saying how that was measured.

So this PC's network is one of the cases that fails over IPv4, unless the other side is open or both sides have IPv6. Many mobile networks may be the same, which matters most for the phone app.

### What Punch does in the NAT lab

`core/punch-core/tests/nat_lab.rs` runs two copies of Punch in separate simulated networks, each behind its own router, and lets them chat through simulated relays. Every device is 10 ms from its router in each direction. Five rounds on 29 December 2026, 105 sessions; times are the middle and the longest of five.

| Host | Guest | Direct | Time until direct |
|---|---|---|---|
| Public address | Any of the four | 20 of 20 | at once |
| Open router | Any of the four | 20 of 20 | at once |
| Normal router | Public address | 5 of 5 | 159 ms, at most 191 ms |
| Normal router | Open router | 5 of 5 | 170 ms, at most 220 ms |
| Normal router | Normal router | 5 of 5 | 165 ms, at most 174 ms |
| Normal router | Hard router | **0 of 5** | stays on the relay |
| Hard router | Public address | 5 of 5 | 169 ms, at most 204 ms |
| Hard router | Open router | 5 of 5 | 172 ms, at most 202 ms |
| Hard router | Normal router | **0 of 5** | stays on the relay |
| Hard router | Hard router | **0 of 5** | stays on the relay |
| Normal router with IPv6 | The same | 5 of 5 | 166 ms, at most 183 ms |
| Normal router with IPv6 | Hard router with IPv6 | 5 of 5 | 190 ms, at most 293 ms |
| Hard router with IPv6 | The same | 5 of 5 | 168 ms, at most 192 ms |
| Normal router | Office that blocks UDP | **0 of 5** | stays on the relay |
| Hard router | Same network | 5 of 5 | at once, at most 171 ms |

Two normal routers with IPv6 used IPv4 in three of the five sessions and IPv6 in two. When a hard router was on either side and both had IPv6, all ten sessions used IPv6.

**What this shows**

- Every pair that can be punched is punched, in a fraction of a second. That took about four round trips between the devices. With a relay far away it will take longer, which has not been measured. Five sessions for each pair are enough to see a pattern, not a rare failure.
- If the host can be reached from outside, the connection is direct from its first moment.
- Apart from networks that block UDP, the gap is one thing: **a hard router against a normal or hard one, over IPv4.** There Punch stays on the relay every time.
- **IPv6 on both sides closed that gap in all 10 sessions**, also between two hard routers and with firewalls that let nothing in uninvited.
- `punch doctor` described all six kinds of network correctly.

**What it does not show.** The simulated routers follow the rules exactly, and there is no packet loss. Real routers do odd things. Only the tests between real networks below count as proof.

An address that appears late can be missed: when a device started Punch before its IPv6 address was ready, it stayed on the relay for the 12 seconds we watched. The lab now waits for the address. A phone that changes networks could run into this, so N8 has to test it.

### Records on each device

Punch writes one line for each session to `~/.punch/logs/connections.json`: direct or relayed, the time until direct, IPv4 or IPv6, whether the path stayed inside one network, and the likely reason for a relay. It contains no addresses, codes or keys and is never sent anywhere. `punch doctor` sums it up.

- **A path inside one network does not count as hole punching.** Punch recognises the same computer, the same home network and Tailscale's addresses, but not every VPN.
- The reason only covers this side. If the cause is the other network, it says `unknown`. On networks with IPv6 it can also miss a hard router; `punch doctor` checks that separately.
- Sessions that never connected are not recorded.
- Files and pipes did not show whether they were direct until now, although `FEATURES.md` lists it as existing (S5). They do now.

## Plan

In order of value for effort. N1 to N4 come first, because without measurements nobody can say whether the rest helps.

| ID | Work | Helps with |
|---|---|---|
| N1 (built) | **Measure.** Record for each session: direct or relay, time to direct, IPv4 or IPv6, and the reason if it stayed relayed. Local only, never sent anywhere | Knowing the truth |
| N2 (built) | **`punch doctor`.** Checks UDP, IPv6, NAT type and port mapping, and says in plain words what to change | Users who stay on a relay |
| N3 (built) | **NAT test lab in CI.** Every pair in the table above, on simulated networks | Never getting worse unnoticed |
| N4 | **Real network tests** with two devices, see below | Proof |
| N5 | **Exchange addresses early.** Both sides send all their addresses through the encrypted pairing channel, so punching starts at once from both ends | Faster direct connections |
| N6 | **Wait for direct.** Give it a few seconds before sending a large file, show "Trying a direct connection", and keep trying during the transfer | Less data on the relay |
| N7 | **"Direct only" setting.** Refuses to send anything over a relay except what is needed to connect | People who want no relay |
| N8 | **IPv6 and port mapping as real paths.** Test both, request the mapping before the code is shown, and support a fixed port for people who set up forwarding themselves | Hard NATs, with no guessing |
| N9 | **Port guessing** for a normal router against a hard NAT. Iroh does not do this, so it starts as a short experiment with a clear yes or no. [Tailscale calculates](https://tailscale.com/blog/how-nat-traversal-works) a 98% chance after 1,024 tries, with 256 ports open on the hard side. It can look like a port scan to a firewall | The largest remaining gap |
| N10 | **Our own address discovery and coordination,** so that a direct connection does not depend on Iroh's public relays | Independence |

### Recommendation after N1 to N3, waiting for the owner

First one test between two real networks (N4). Then, in this order:

1. **N8, IPv6 and port mapping.** The only sure way past two hard routers. It includes noticing an address that arrives late.
2. **N6, wait for direct.** Punching takes a fraction of a second when it works, so a short wait before a large file costs little and keeps most data off the relay.
3. **N7, "direct only".** Small, and it makes the promise something people can check.
4. **N9, port guessing, as an experiment.** It is the only help for a normal router against a hard one without IPv6. The NAT lab can say yes or no.

Later or not at all:

- **N5, addresses early.** Iroh already exchanges them within its first messages. It would save a fraction of a second.
- **N10, without Iroh's relays.** The most work, and it changes no pair from relay to direct.

## When it is good enough

Targets:

| Case | Target |
|---|---|
| Same network | Direct every time, within 1 second |
| Every pair Iroh supports, in the test lab | Direct every time, within 5 seconds |
| IPv6 on both sides | Direct, whatever the IPv4 NAT |
| Normal router against a hard NAT | Decided after N9 |
| Hard NAT on both sides, no IPv6, no port mapping | Relay, with the reason shown |
| Network changes during a transfer | Continues, and becomes direct again within 10 seconds |

**No release of the apps until the real network tests have been run and their results published in `TEST_REPORT.md`.**

## Real network tests

How to run one, with two computers that both have this version of Punch:

1. Connect device 1 to the home Wi-Fi and device 2 to a phone's hotspot. **Turn off Tailscale and every other VPN on both, and turn off Wi-Fi on the phone,** or its hotspot may share the home network.
2. Run `punch doctor` on both and keep the output.
3. On device 1 run `punch generate`. On device 2 run `punch connect <code>`.
4. Leave it open for 30 seconds. It says "Connected directly." or "Connected through an encrypted relay.", and again if that changes. Then press Ctrl+C on device 2.
5. Repeat it with device 2 making the code.
6. Send a file of about 100 MB each way with `punch send` and `punch receive`, and note the time.
7. Run `punch doctor` on both again. The last lines sum up the sessions. The details are in `~/.punch/logs/connections.json`.

At least 20 attempts for each pair. Record direct or relay, time to direct, and speed.

| Device 1 | Device 2 |
|---|---|
| Home Wi-Fi | Phone hotspot |
| Home Wi-Fi | Another home |
| Home Wi-Fi | Office or campus |
| Phone on mobile data | Home Wi-Fi |
| Phone on mobile data | Phone on another provider |
| Any of these, IPv4 only | The same, with IPv6 |

**Turn off Tailscale and other VPNs on both devices first.** Punch would find a path through them and report it as direct, although nothing was punched.

## What cannot be promised

- Two hard NATs without IPv6 or port mapping have no practical direct path. Guessing does not help: Tailscale calculates 0.01% after 20 seconds.
- Networks that block UDP allow no direct path at all.
- A direct connection shows each device the other's IP address. "Direct" must not be described as anonymous.

A relay stays available for these cases, encrypted and clearly labelled, unless "direct only" is on.
