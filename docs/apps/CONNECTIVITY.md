# Direct connections first

**Goal, set by the owner on 29 December 2026:** hole punching is what Punch is for. A direct connection is the normal case and has to work outstandingly well. The relay is only the last resort.

**Status: plan and targets approved on 29 December 2026.** No code has changed yet.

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
- No Punch test covers NAT. All of them run on one computer with relays off.

### What was measured (one PC, one Wi-Fi network, 29 December 2026)

| Check | Result |
|---|---|
| Public IPv4 port | **Changes with the destination.** Iroh reports `mapping_varies_by_dest_ipv4: true`, a "hard" NAT |
| Router port mapping | UPnP failed in the one run checked |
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

## Plan

In order of value for effort. N1 to N4 come first, because without measurements nobody can say whether the rest helps.

| ID | Work | Helps with |
|---|---|---|
| N1 | **Measure.** Record for each session: direct or relay, time to direct, IPv4 or IPv6, and the reason if it stayed relayed. Local only, never sent anywhere | Knowing the truth |
| N2 | **`punch doctor`.** Checks UDP, IPv6, NAT type and port mapping, and says in plain words what to change | Users who stay on a relay |
| N3 | **NAT test lab in CI.** Every pair in the table above, on simulated networks | Never getting worse unnoticed |
| N4 | **Real network tests** with two devices, see below | Proof |
| N5 | **Exchange addresses early.** Both sides send all their addresses through the encrypted pairing channel, so punching starts at once from both ends | Faster direct connections |
| N6 | **Wait for direct.** Give it a few seconds before sending a large file, show "Trying a direct connection", and keep trying during the transfer | Less data on the relay |
| N7 | **"Direct only" setting.** Refuses to send anything over a relay except what is needed to connect | People who want no relay |
| N8 | **IPv6 and port mapping as real paths.** Test both, request the mapping before the code is shown, and support a fixed port for people who set up forwarding themselves | Hard NATs, with no guessing |
| N9 | **Port guessing** for a normal router against a hard NAT. Iroh does not do this, so it starts as a short experiment with a clear yes or no. [Tailscale calculates](https://tailscale.com/blog/how-nat-traversal-works) a 98% chance after 1,024 tries, with 256 ports open on the hard side. It can look like a port scan to a firewall | The largest remaining gap |
| N10 | **Our own address discovery and coordination,** so that a direct connection does not depend on Iroh's public relays | Independence |

N5, N6 and N8 may turn out to be partly done by Iroh. N1 and N3 show which.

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
