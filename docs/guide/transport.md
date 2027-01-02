# Transport

Vehicles, rails, stockers and blocking in the AMHS model.

## In short

**Use it when:** Moves between tools may matter: vehicles, intrabay rides, blocking.

```bash
wafertwin run SPEC --vehicles 60 --stocker --intrabay --rail-blocking 2
```

- Vehicles that only drive hardly block each other. Loading on the line does, and a second lane there wins it back.
- HVLM needs about 4 to 6 vehicles a bay for the rides inside the bays; with 1 it jams.
- Each option adds detail and run time; travel times alone are enough where transport is no bottleneck.

## Vehicles

Vehicle contention: with `Scenario.vehicle_contention` (CLI `--vehicles
N`) every move needs one of the AMHS graph's `vehicles`. A lot asks for
one (`move_request`); the free vehicle nearest to it drives empty to its
bay, loads it (`move_start` with `vehicle_id`) and delivers it. When none
is free, lots wait, the highest priority first, then in request order.
`kpis.json` gets a `transport` section: moves, mean and longest wait,
mean empty run, mean move time and vehicle utilization, to size the fleet.
The 3D viewer shows each vehicle above the rail, blue when loaded (from
`scene.json`'s `vehicles`). Vehicles do not block each other on the rail
yet. Without a stocker, fetching a lot from the line's start takes no
empty run (they jump there in the viewer).

## Acceleration

Acceleration: `AmhsGraph.vehicle_accel_m_s2` and `vehicle_decel_m_s2`
(CLI `--vehicle-accel A --vehicle-decel D`, Python `run(vehicle_accel_m_s2=)`;
read from SMAT2022 workbooks) make every trip, loaded or empty, interbay
or intrabay, start and end at a standstill: a trapezoidal speed profile,
a triangular one when the trip is too short to reach full speed
(`AmhsGraph::ramp_min`). Speed limits count as longer rail, so the ramps
are those of full speed. With rail blocking the vehicle sets off later
by the ramps' minutes and then drives edge by edge at full speed.

## Line stocker

Line stocker: `amhs.add_stocker(graph, name, x_m)` (CLI `--stocker`, which
puts `STOCKER` in front of the first bay) adds a stocker port on the loop.
Lots are released there and carried back there to ship, so every move,
the first and the last too, is a real AMHS move with an empty run; the
viewer draws the stocker.

## Intrabay rails and vehicles

Intrabay rails: `amhs.add_intrabay(graph, layout, tool_groups, equipment)`
(CLI `--intrabay`) runs a two-way rail up the middle of each bay's aisle
and gives every tool a load port on its face towards the aisle. A job then
starts when its lots have ridden from the bay's port to the tool (handling
plus rail time; tool state `LOAD`, light blue in the viewer), and a lot's
next move starts with the way back. On the mini fab (14 days) cycle time
grows from 13.17 to 13.53 h. With `Scenario.intrabay_vehicles` N (CLI
`--intrabay-vehicles N`, with `--intrabay` or `--smat`; not with
`deliver_to_tool_bay`) each bay has N vehicles of its own for those
rides: a job's lots ask for one at track-in and the job starts when the
last is at the load port; a lot asks for one at track-out before its
next move. First come first served, the free vehicle nearest to the
ride's start (empty runs over the rail). `intrabay_move` events (value =
minutes waited) and `kpis.json` `intrabay` (rides, vehicles, mean and
longest wait). Mini fab 14 days: 1 a bay CT 13.53 -> 13.78 h (wait 0.38
min), 2 a bay 13.56 h. HVLM on the SMAT rails, 500 vehicles, 90 days, 39
bays of ~37 tools: 1 a bay jams (382 lots shipped, wait 9.5 min), 2
a bay 1,232 lots, 4 a bay 2,547 / 802.6 h (wait 0.3 min), 6 and 8 a bay
2,610 / 797.6 and 2,591 / 803.7 h against 2,640 / 788.1 h riding
without vehicles. With `Scenario.intrabay_blocking` (a `RailBlocking`;
CLI `--intrabay-blocking M`, `--intrabay-ports-on-line`; needs
`intrabay_vehicles`) those vehicles drive edge by edge as under rail
blocking, on a rail state of their own (the main line's vehicles do not
see them): an edge holds `max(1, floor(L / spacing_m))`, and with
ports on the line a vehicle loading or unloading stops the ones behind
it. Each ride ends in an `intrabay_arrive` event (value = minutes
blocked; only in this mode), `kpis.json` `intrabay.mean_blocked_min`.
Two-way aisle rails are two lanes (no head-on conflicts). A lone
vehicle takes as long as without blocking. HVLM, same runs, shipped /
CT h (blocked min a ride):

| vehicles a bay | free | spacing 2 m | + ports on the line |
| --- | --- | --- | --- |
| 4 | 2,547 / 802.6 | 2,565 / 808.0 (0.00) | 2,348 / 846.6 (0.25) |
| 6 | 2,610 / 797.6 | 2,605 / 801.3 (0.00) | 2,547 / 810.1 (0.35) |
| 8 | 2,591 / 803.7 | 2,613 / 795.4 (0.00) | 2,568 / 807.0 (0.41) |

Spacing alone costs nothing (as on the main line); loading on the rail
does: 4 a bay lose 8 % of the output (the wait for a vehicle grows from
0.3 to 1.0 min), and 6 to 8 are needed to come within 3 %, where more
vehicles wait more behind each other but less for a free one.
`RailBlocking.lanes` (CLI `--lanes N` with `--rail-blocking`,
`--intrabay-lanes N` with `--intrabay-blocking`; default 1) gives every
edge N one-way lanes: it holds N times the vehicles, and a vehicle
loading on the line stops the ones behind it only while every lane of
its edge is held, so the others overtake it. HVLM, same runs, ports on
the line, shipped / CT h (blocked min a ride):

| vehicles a bay | one lane | two at the ports | two lanes | free |
| --- | --- | --- | --- | --- |
| 4 | 2,348 / 846.6 (0.25) | 2,487 / 815.1 (0.01) | 2,568 / 805.5 (0.01) | 2,547 / 802.6 |
| 6 | 2,547 / 810.1 (0.35) | 2,606 / 797.8 (0.02) | 2,590 / 794.5 (0.02) | 2,610 / 797.6 |
| 8 | 2,568 / 807.0 (0.41) | 2,588 / 798.0 (0.02) | 2,624 / 798.8 (0.02) | 2,591 / 803.7 |

Two lanes everywhere win back the whole loss of loading on the rail: 4
vehicles a bay do as well as without blocking (the wait for a vehicle
falls from 1.0 to 0.3 min). `AmhsEdge.lanes` sets one edge's lanes
(None: `RailBlocking.lanes`); `wafertwin_amhs::widen_at_ports(graph,
n)` (CLI `--port-lanes N`) gives N lanes to the edges where vehicles
stop to load: the edges into each port (a tool's load port, a stocker
or a bay's `port-{bay}`, a junction on SMAT2022 rails), or into a
spur's junction when the port ends a spur. On HVLM that is 1,124 of
4,588 edges (2.85 of 11.2 km). There ("two at the ports" above) the
blocked time is that of two lanes everywhere; seeds 0-2 at 4 a bay:
2,517 lots shipped / CT 808.0 h, two lanes everywhere 2,551 / 807.2,
free 2,546 / 803.3 (seeds spread +/- 25 lots). Without the bay ports
(first version) the busy bay entries stayed one lane and 4 a bay lost
half the blocked time only.
`RailBlocking.single_track` (CLI `--single-track` with
`--rail-blocking`, `--intrabay-single-track` with
`--intrabay-blocking`) makes a two-way rail one track: a vehicle
reserves the whole run of two-way edges ahead of it for its direction
before it enters, and waits in front of it while an oncoming vehicle
holds it (counted as blocked time). Off, nothing changes. On the
generated large fab (30 days, 60 line vehicles, intrabay rails, 88 of
106 aisle edges two-way; no bay vehicles 1,277 / 145.9 h), shipped /
CT h (blocked min a ride):

| vehicles a bay | free | two lanes | one track | lanes + ports on the line | track + ports on the line |
| --- | --- | --- | --- | --- | --- |
| 2 | 1,171 / 167.6 | 1,178 / 167.9 (0.00) | 1,169 / 169.7 (0.01) | 1,160 / 169.6 (0.05) | 1,167 / 169.6 (0.06) |
| 3 | 1,270 / 148.2 | 1,269 / 148.2 (0.00) | 1,265 / 148.4 (0.01) | 1,267 / 149.4 (0.11) | 1,266 / 149.8 (0.15) |
| 4 | 1,275 / 146.3 | 1,278 / 146.7 (0.00) | 1,275 / 146.3 (0.01) | 1,271 / 147.7 (0.15) | 1,269 / 148.9 (0.25) |

A bay aisle is a dead-end spur, so oncoming vehicles meet rarely: one
track costs at most ~1 h CT, less than loading on the rail. 1 a bay
jams whatever the rail (436-438 shipped). The viewer draws the bay vehicles along the intrabay rail, teal when loaded
(scene.json `intrabay_vehicles`: per vehicle `[t0, t1, loaded, [[x,
y], ...]]` along the rail nodes; times as the simulator's for the rail
distance, the loaded run ending at `intrabay_arrive` with blocking).
`amhs.rail_graph(rails, ports)` builds a
network from drawn rails: points within 5 cm join, a rail ending on another
splits it, each port gets a spur to the nearest rail; ports cut off from
the others are reported.

## Rail blocking

Rail blocking: with `Scenario.rail_blocking` (CLI `--rail-blocking M`, with
`--vehicles`) vehicles drive their path edge by edge. An edge of length L
holds `max(1, floor(L / spacing_m))` vehicles; a vehicle that finds the
next edge full waits at the end of its own, in arrival order, holding up
the ones behind it. A vehicle at a port stands off the rail. Each move's
`move_end.value` is the minutes its vehicle was blocked (fetching and
carrying the lot), `kpis.json` `transport.mean_blocked_min` their mean.
Vehicles that wait for each other in a circle stop the run with an error
(`RuntimeError` in Python). The mini fab hardly blocks (0.0 min a move with
4 vehicles at 10 m); on a small two-bay loop with one vehicle an edge, 50
of 1,863 moves wait. With `RailBlocking.ports_on_line` (CLI
`--ports-on-line`) the ports stand on the main line: a vehicle loading or
unloading stops on the rail for half the handling minute each, and the
vehicles behind it wait (a spur port counts as standing at its junction).
A lone vehicle's times stay the same.
