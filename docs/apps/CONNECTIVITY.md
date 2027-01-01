# Direct connections first

**Goal, set by the owner on 29 December 2026:** hole punching is what Punch is for. A direct connection is the normal case and has to work outstandingly well. The relay is only the last resort.

**Status, 29 December 2026:** the plan is approved and all of it except the real network tests (N4) is built on `feat/direct-first`, not merged. The owner asked for everything to be built first and will test it in one go, together with the app.

## Where we are

### How it works (`feat/direct-first`)

1. Each device asks relays for its public address, and its router to open a port (UPnP, PCP or NAT-PMP).
2. Both meet on Punch's server, pair with the code, and send each other all their addresses, encrypted.
3. **Both send at the same moment.** Each packet opens the sender's own router for the other one. A relay carries the first messages if they arrive earlier that way.
4. If the session is still on a relay after 1.5 seconds, the devices compare their routers. If exactly one is hard, they guess a port (see below).
5. As long as a relay is in use, Punch makes Iroh try again after 5, 10 and 20 seconds and then every 30. Iroh alone waits a minute.
6. Files of 4 MB or more, and pipes, wait up to 12 seconds for a direct path. They start earlier if everything has been tried.
7. With `--direct-only` on either side, nothing starts before the path is direct, and the session ends if the path is lost.

**Port guessing.** The device behind the hard router opens up to 256 ports towards the other one. The other one knocks on the last known port, its 256 neighbours and 2,048 random ones, 400 a second. If the router picks ports at random, that finds an open one with a probability of 99.97%. Only a device that knows a secret from the encrypted connection gets an answer. Iroh cannot use the socket that was found, so a small tunnel on each device passes its packets on. They stay encrypted by Iroh.

### What building it brought to light

Read in Iroh 1.7.0's code, and each fix confirmed in the lab:

- **Iroh gives up after about 4 seconds and tries again only after 60.** A path that opens in between stayed unused for up to a minute.
- **Iroh asks the router for a port only with UPnP.** It never finds out whether the router speaks PCP or NAT-PMP, so those were never used. Punch now does this itself.
- **Punch sent an old address.** The host fixed its address when it began to wait. A port that opened later, or another network, was never passed on.
- **Iroh's server does not start as "address discovery only"** with the setting meant for that. `deploy/discovery` uses another one, see N10.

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

`core/punch-core/tests/nat_lab.rs` runs two copies of Punch in separate simulated networks, each behind its own router, and lets them chat through simulated relays. Every device is 10 ms from its router in each direction. Times are the middle and the longest.

| Host | Guest | Before (five rounds) | Now (three rounds) |
|---|---|---|---|
| Public address or open router | Any of the four | 40 of 40, at once | 24 of 24, at once |
| Normal router | Public address or open router | 10 of 10, 159 to 220 ms | 6 of 6, **at once** |
| Normal router | Normal router | 5 of 5, 165 ms | 3 of 3, **at once** |
| Hard router | Public address or open router | 10 of 10, about 170 ms | 6 of 6, about 170 ms |
| Normal router | Hard router | **0 of 5** | **3 of 3**, 3.2 s, at most 3.4 s |
| Hard router | Normal router | **0 of 5** | **3 of 3**, 2.3 s, at most 2.5 s |
| Hard router | Hard router | 0 of 5 | 0 of 3, stays on the relay |
| Hard router that opens a port (NAT-PMP) | Hard router | not tested | 3 of 3, 0.7 s, at most 0.8 s |
| Hard router with a fixed port | Hard router | not tested | 3 of 3, at once |
| IPv6 on both sides, any router | The same | 15 of 15, 166 to 190 ms | 9 of 9, **at once** |
| Normal router | Office that blocks UDP | 0 of 5 | 0 of 3, stays on the relay |
| Hard router | Same network | 5 of 5 | 3 of 3, at once |

"At once" means that the connection was direct from its first moment, without a relay.

More situations, three rounds each:

| Situation | Result |
|---|---|
| Direct only, normal against hard router | Direct in 3 of 3, 2.3 s, at most 3.3 s |
| Direct only, two hard routers | Refused in 3 of 3, before the session began |
| Two normal routers, a server that only tells addresses, no relay | Direct in 3 of 3, at once |
| Two normal routers, UDP blocked for the first 6 seconds | Direct in 3 of 3 after 5.7 s at most. Iroh alone would wait a minute |
| A 16 MB file, normal against hard router | Direct in 3 of 3 |

**Port guessing, all runs together:** direct in 32 of 32 sessions, after 2 to 4.8 seconds. Twenty of them were extra rounds only for this. In CI until 30 December 2026: 244 of 245, half of them within 2.4 seconds, the slowest after 5.4. The one that failed stayed on the relay for its whole session, because Punch guesses only once.

**Speed.** A guessed path goes through a small tunnel on each device. With an optimised build and files in memory, a 256 MB file ran at 14 to 15 MB/s through it and at 14 to 19 MB/s without it (two transfers each, over 40 ms round trips).

**Speed over simulated lines.** `cargo test --release -p punch-core --features nat-lab --test nat_lab -- speed` copies a file between simulated networks. This is in MB/s, the better of two runs each, on computers of GitHub on 1 and 2 January 2027. "Before" has the settings of Iroh:

| From and to | Possible | Before | Now | Before, in order | Now, in order |
|---|---|---|---|---|---|
| Ethernet to Ethernet | 125 | 62.7 | 69.9 | 60.0 | 71.0 |
| Wi-Fi to Wi-Fi | 25 | 2.0 | 22.2 | 7.3 | 22.1 |
| Wi-Fi to 4G | 5 | 0.5 | 4.2 | 1.5 | 4.3 |
| 4G to Wi-Fi | 5 | 0.8 | 4.3 | 4.4 | 4.4 |
| Wi-Fi to 5G | 25 | 0.5 | 6.7 | 3.7 | 20.5 |
| 5G to Wi-Fi | 6 | 0.9 | 5.6 | 5.6 | 5.6 |
| Ethernet to 5G | 37 | 0.0 | 7.6 | 2.5 | 30.4 |
| Ethernet to 5G, nothing lost | 37 | 1.5 | 17.5 | 30.6 | 30.3 |
| Bad Wi-Fi to Ethernet | 3 | 0.5 | 2.8 | 1.6 | 2.8 |
| Fast Wi-Fi to fast Wi-Fi | 125 | | 18.9 | | 79.9 |
| Ethernet to fast 5G | 125 | | 15.8 | | 68.2 |
| Ethernet with 2.5 Gbit/s | 312 | | 80.7 | | 73.6 |

- **What was slow:** QUIC takes a packet for lost when three later ones have arrived before it, and then slows down. Wi-Fi and mobile data let packets overtake each other. Now only time counts. Without that change, nothing else made a clear difference.
- **BBR instead of CUBIC** does not take each lost packet for a full line. `flow.rs` adds what it is missing, see below.
- **"In order" means that no packet overtakes another.** In the other columns nearly all of them do, which is far more than in real networks. A real one is somewhere between the two. On 5G and fast Wi-Fi, that makes the largest difference, and there is still something to gain.
- **About 70 to 80 MB/s is the limit of the lab and not of Punch.** Both sides, the network and the encryption share four processors of one computer there. Without simulated networks, the same computer sends a file of 1 GB to itself at 280 MB/s, including every check. A cable with 1 Gbit/s takes about 118. **Nobody has measured two real computers yet.**
- Up to 20 MB are on the way at a time, and 2.5 MB for each stream. A device keeps that much at most if a program does not read.

**Films through a forwarded port.** `-- films` plays them like a media server does, for example Jellyfin: twenty pieces of 3 seconds, each after a pause, and then 30 seconds in one go. A film goes on as long as each piece takes less than 3 seconds. The time in seconds for the slowest of the twenty, the worst of eight runs now, and of two before:

| Line | Film | Before | Now |
|---|---|---|---|
| Fiber to Wi-Fi | 20 Mbit/s | 3.9 | 0.8 |
| Fiber to Wi-Fi | 80 Mbit/s (4K) | did not finish | 1.7 |
| Slow upload (20 Mbit/s) to Wi-Fi | 8 Mbit/s | 1.9 | 2.2 |
| Fiber to mobile data | 8 Mbit/s | did not finish | 1.5 |
| Fiber to 5G | 40 Mbit/s | did not finish | 1.7 |
| Fiber to fiber | 80 Mbit/s | 1.0 | 1.0 |

- **BBR alone was not enough for them.** A film sends less than the line can take, and after each lost packet BBR took the little that there was for the limit. A piece of 3 seconds then took up to 5. So Punch remembers what really arrived in a short time, and lowers it only if more than a tenth gets lost or packets wait in a full line.
- **Not tested with a real Jellyfin server.** If it has to change a film for a device first, its own computer may be too slow, and Punch cannot help with that.

**The screen on a TV in another network.** `-- tv` shows pictures of the size that they should have, 30 in a second, and sound for three minutes, on a pretended TV behind a paired device. The owner wanted this only if it is reliable. The bar: on a line to another continent, with 160 ms there and back and 3 % of all packets lost, no picture may stand still for more than half a second, several times in a row. The worst of three rounds in a row on 2 January 2027, on a laptop:

| Line | Longest time with the same picture | Pictures that came, of 5401 | Mbit/s, middle |
|---|---|---|---|
| Fiber to fiber | 0.05 s | all | 6.0 |
| Wi-Fi to Wi-Fi | 0.05 s | all | 6.0 |
| To another continent, 3 % lost | 0.17 s | 5391 | 6.0 |
| Mobile data to Wi-Fi | 0.05 s | 5400 | 6.0 |
| Bad Wi-Fi to fiber | 0.04 s | all | 6.0 |
| Slow upload (3 Mbit/s) to Wi-Fi | 0.70 s, once in three minutes | 5374 | 1.4 |

- More than 6 Mbit/s was not asked for. The connection did not break once.
- **With 3 Mbit/s of upload, it is only just good enough.** A whole picture of a screen full of text has 150 KB, which alone takes such a line 0.4 seconds.
- **What had made it stop, for up to 5 seconds:** QUIC allowed only so much on the way at a time. Far away, a few large pictures filled that, and when a Wi-Fi was gone for a moment, all of it was lost and QUIC waited longer and longer before it tried again. Now `punch-tv` alone decides how much goes out: less when packets get lost or arrive late, and nothing new while it is stuck.
- A picture is on the TV 0.8 seconds after it was taken, and 0.4 in the same network. That is fine for films and slides, and too late for games.
- **Never tried between two real networks, or with a real TV.**

**What this shows**

- The gap that was left is mostly closed: a hard router against a normal one becomes direct, in a few seconds.
- Two hard routers over IPv4 stay on the relay unless one of them opens a port. IPv6 on both sides avoids the question.
- `punch doctor` described all six kinds of network correctly.

**What it does not show.** The simulated routers follow the rules exactly, pick ports at random, and lose no packets, except when the speed is measured. Real routers do odd things, and guessing depends on them most of all. Only the tests between real networks below count as proof.

### Records on each device

Punch writes one line for each session to `~/.punch/logs/connections.json`: direct or relayed, the time until direct, IPv4 or IPv6, whether the path stayed inside one network, and the likely reason for a relay. It contains no addresses, codes or keys and is never sent anywhere. `punch doctor` sums it up.

- **A path inside one network does not count as hole punching.** Punch recognises the same computer, the same home network and Tailscale's addresses, but not every VPN.
- `guessed` says that the path needed port guessing. Then the time until direct includes the guessing.
- The reason only covers this side. If the cause is the other network, it says `unknown`. On networks with IPv6 it can also miss a hard router; `punch doctor` checks that separately.
- Sessions that never connected are not recorded.
- Files and pipes did not show whether they were direct until now, although `FEATURES.md` lists it as existing (S5). They do now.

## Plan

| ID | Work | State |
|---|---|---|
| N1 | Record how each session connected, on this device only | Built |
| N2 | `punch doctor` | Built |
| N3 | NAT test lab in CI | Built. Has run under WSL, not on GitHub yet |
| N4 | **Real network tests** with two devices, see below | **Open. The only real proof** |
| N5 | Exchange addresses early, and send from both sides at once | Built |
| N6 | Wait for direct before large files and pipes, say so, and keep trying | Built |
| N7 | "Direct only": `--direct-only`, `PUNCH_DIRECT_ONLY=1`, or `with_direct_only` in the library | Built. The local HTTP API has no field for it yet, only the variable |
| N8 | IPv6, port mapping and a fixed port (`PUNCH_UDP_PORT`) | Built |
| N9 | Port guessing | **The answer of the experiment is yes,** in the lab. Built and always on |
| N10 | Independence from Iroh's relays | Built, but Iroh's relays stay the default. `PUNCH_RELAY` takes several servers, sessions work with no relay at all, and `deploy/discovery` has a server that only tells addresses. It has only been started once with a test certificate, never deployed |

**Not done:**

- Port guessing runs once in a session. If a guessed path breaks, only Iroh's own attempts and the relay are left.
- Moving to another network during a transfer has not been tested.
- With a single address server and no Iroh relays, Punch cannot tell that a router is hard, so it does not guess.

## When it is good enough

Targets:

| Case | Target |
|---|---|
| Same network | Direct every time, within 1 second |
| Every pair Iroh supports, in the test lab | Direct every time, within 5 seconds |
| IPv6 on both sides | Direct, whatever the IPv4 NAT |
| Normal router against a hard NAT | Direct in 9 of 10 sessions, within 10 seconds (proposed, after N9) |
| Hard NAT on both sides, no IPv6, no port mapping | Relay, with the reason shown |
| Network changes during a transfer | Continues, and becomes direct again within 10 seconds |

**No release of the apps until the real network tests have been run and their results published in `TEST_REPORT.md`.**

## Real network tests

How to run one, with two computers that both have this version of Punch:

1. Connect device 1 to the home Wi-Fi and device 2 to a phone's hotspot. **Turn off Tailscale and every other VPN on both, and turn off Wi-Fi on the phone,** or its hotspot may share the home network.
2. Run `punch doctor` on both and keep the output. If both say that the router is hard and IPv6 does not work, a relay is expected.
3. On device 1 run `punch generate`. On device 2 run `punch connect <code>`.
4. Leave it open for 30 seconds. Guessing a port takes some seconds. It says "Connected directly." or "Connected through an encrypted relay.", and again if that changes. Then press Ctrl+C on device 2.
5. Repeat it with device 2 making the code.
6. Send a file of about 100 MB each way with `punch send` and `punch receive`, and note the time. Repeat it once with `punch --direct-only send`.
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
- Port guessing has only met simulated routers. Real ones may limit how many ports a device can open or treat it as an attack, and some mobile networks share one address among many customers.
- Guessing sends about 2,300 small packets to the other device's public address within six seconds. A firewall can take that for a port scan.
- "Direct only" means that no session data is sent before the path is direct. If that path is lost, a few encrypted packets can take the relay before Punch ends the session.
- Networks that block UDP allow no direct path at all.
- A direct connection shows each device the other's IP address. "Direct" must not be described as anonymous.

A relay stays available for these cases, encrypted and clearly labelled, unless "direct only" is on.
