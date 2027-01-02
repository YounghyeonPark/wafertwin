//! `wafertwin run SPEC [--out DIR] [--horizon-h H] [--seed N] [--no-failures]
//! [--sensor-period-min M] [--target-utilization U] [--layout LAYOUT.json]
//! [--format text|parquet [--stream]] [--alarms-apart] [--scene-hours H] [--vehicles N] [--rail-blocking M] [--ports-on-line] [--stocker] [--intrabay]
//! [--solver bay-grid|bay-rows|bay-spine] [--bay-buffer K [--stocker-lots N]
//! [--stocker-handling MIN] [--stocker-cranes N] [--hold-at-origin [--port-lots N]]] [--smat SMAT.xlsx]
//! [--equipment EQUIPMENT.json]`
//!
//! `wafertwin tune SPEC [--control workload|conwip] [--max-loss F] [--tolerance F] [--seeds N] [--max-seeds K]
//! [run options]`
//!
//! `wafertwin tune-pm SPEC [--types A,B] [--factors F,..] [--max-loss F] [--seeds N] [--max-seeds K] [--min-gain F]
//! [--passes N] [--confirm-seeds M] [--from-plan [--plan-group]] [--max-stretch X] [--campaigns] [--objective cycle-time|shipped|shipped-first|worth[-lead]:W]
//! [--out EQUIPMENT.json] [run options]`
//!
//! `wafertwin tune-joint SPEC [--control workload|conwip] [--types A,B] [--factors F,..] [--max-loss F] [--seeds N]
//! [--max-seeds K] [--min-gain F] [--tolerance F] [--rounds R] [--confirm-seeds M] [--baseline-seeds B]
//! [--from-plan [--plan-group]] [--max-stretch X] [--campaigns] [--objective cycle-time|shipped|shipped-first|worth[-lead]:W] [--worths W,.. [--worths-lead]]
//! [--out EQUIPMENT.json] [run options]`
//!
//! `wafertwin downtime SPEC [--types A,B] [--causes pm,failures,setups] [--seeds N] [run options]`
//!
//! `wafertwin break-even SPEC [--types A,B [--together]] [--pm-factor F] [--objective cycle-time|shipped|worth[-lead]:W]
//! [--seeds N] [--max-factor F] [--min-factor F] [--tolerance X] [--case NAME=EQUIPMENT.json]... [run options]`
//!
//! `wafertwin improve SPEC [--types A,B] [--levers tool,setups:F,repairs:F,failures:F,scrap:F,pm:F,split:N:H,merge:W:H,cover:G,alike] [--combo T=L+T=L]...
//! [--greedy N [--rerank K] [--cost [T=]L=C]... [--budget B] [--budgets B,.. [--price-factors F,..]] [--worths W,.. [--worths-lead]] [--tune workload|conwip [--max-loss X] [--tolerance X]]]
//! [--base T=L+T=L] [--objective cycle-time|shipped|shipped-first|worth[-lead]:W] [--seeds N [--max-seeds K]] [--confirm-seeds M] [--refine N [--refine-seeds K]] [run options]`
//!
//! `wafertwin keep-up SPEC [--seeds N [--max-seeds K]] [--confirm-seeds M] [--from-h H] [--slack X] [--step X]
//! [--tolerance X] [--max-factor F] [--min-factor F] [--base T=L+T=L] [run options]`
//!
//! `wafertwin load-curve SPEC [--line NAME=T=L+T=L]... [--factors F,..] [--seeds N] [--from-h H] [--slack X]
//! [--base T=L+T=L] [--case NAME=EQUIPMENT.json]... [run options]`
//!
//! `wafertwin fit EVENTS [--then EVENTS]... ... [--start-ages AGES.json]... [--in-use] [--service SERVICE.json]... [--service-draft DRAFT.json] [--set-apart] [--key-of MAP.json]... [--select [--criterion aic|bic] | --pm-clock stops|runs] [--restoration R]
//! [--restoration-of KEY=R]... [--major-mttr-of KEY=H]... [--plan-group seen|together|staggered] [--mttr-h H] [--pm-h H] [--plan-restoration R] [--plan-restoration-of KEY=R]... [--alpha A] [--cycles N] [--seed N] [--no-plan] [--out FIT.json]
//! [--spec SPEC --equipment-out EQUIPMENT.json [--equipment-range] [--with-plans]]`
//!
//! `wafertwin schema [--out DIR] [--check]`
//!
//! `wafertwin import WORKBOOK.xlsx [--out SPEC.json]`
//!
//! `wafertwin generate [--tool-types N] [--layers L] [--products P] [--wafer-starts W]
//! [--lot-size K] [--rows R] [--seed N] [--target-utilization U] [--out SPEC.json]`

use std::path::PathBuf;
use std::process::ExitCode;

use wafertwin_cli::{
    Control, Format, JointTrial, JointTuning, Knob, Options, PmTrial, PmTuning, Trial, Tuning, equipment_from_json,
    paired_difference, report, run_example, tune_joint, tune_pm, tune_release_with,
};

const USAGE: &str = "usage: wafertwin run SPEC [--out DIR] [--horizon-h H] [--seed N] [--no-failures]
                   [--sensor-period-min M] [--target-utilization U] [--layout LAYOUT.json]
                   [--format text|parquet [--stream]] [--alarms-apart] [--scene-hours H] [--vehicles N] [--rail-blocking M]
                   [--ports-on-line] [--stocker] [--single-track] [--intrabay [--intrabay-vehicles N [--intrabay-blocking M
                   [--intrabay-ports-on-line] [--intrabay-single-track] [--intrabay-lanes N]]]] [--lanes N] [--port-lanes N]
                   [--vehicle-accel A [--vehicle-decel D]]
                   [--solver bay-grid|bay-rows|bay-spine] [--layout-rows R]
                   [--batch-policy max_wait|look_ahead [--look-ahead-steps N] [--batch-wait-weight W]] [--dispatch RULE] [--conwip N]
                   [--bottleneck-h H [--bottleneck GROUP]] [--reserve-ahead] [--pm-stagger] [--pm-window H] [--release-factor F]
                   [--deliver-to-tool-bay [--send-to-free-tool | --pre-dispatch]]
                   [--transport-min M [--transport-offset O]]
                   [--bay-buffer K [--stocker-lots N] [--stocker-handling MIN]
                   [--stocker-cranes N] [--hold-at-origin [--port-lots N]]]
                   [--smat SMAT.xlsx] [--equipment EQUIPMENT.json]

Runs requirements -> capacity -> layout -> AMHS -> simulation -> sensors -> KPIs -> 3D
for the fab spec SPEC and writes the outputs into DIR (default: SPEC's folder/out).
SPEC is a fab spec (.json) or an SMT2020 workbook (.xlsx). Tool groups fixed in
the spec replace the capacity plan.
--layout uses a given layout (e.g. the Python reference's) instead of solving one.
--solver bay-rows puts the bays in as many rows as the cleanroom's width needs and
orders them by lot flow (default bay-grid: one row in tool-group order);
bay-spine does the same with the rows in pairs facing each other across an
aisle, each aisle served by a racetrack with crossovers at every bay.
Both order the bays by simulated annealing on the flow-weighted distance.
--conwip N holds planned releases back while N lots are in the line (CONWIP);
each ship lets the oldest waiting order in.
--bottleneck-h H holds them back while the lots in the line bring more than H
hours of work per tool to the bottleneck (--bottleneck GROUP, default the group
of the highest planned utilization) that it has not started yet.
--release-factor F scales every product's wafer starts after the capacity plan
and layout: the line planned for the spec, loaded F times as much.
--pm-stagger spreads the PM phases over each group's tools (run, fit and, before
they start, the searches warn when a group's tools do their PMs at the same time): of n tools the k-th
starts k/n of the way into each PM interval (wafers or hours), as in a line
that has run for a while; otherwise all start at zero and a group's PMs fall
due together. --pm-window H lets PMs start only at stops of the whole line, every
H hours: each PM at the stop nearest to when it falls due. With nothing coming in
while a group is down less piles up than when each group stops at an hour of its
own; with --pm-stagger a share of each group's tools stops each time.
--reserve-ahead makes a super hot lot hold a tool at its next step from its
track-in at the current one (SMT2020's reservation), so the tool is free when
it arrives; without it the lot holds one from its move there.

--deliver-to-tool-bay: a lot run on a tool outside its group's bay (SMAT
layouts) rides on from the group's bay to the tool's bay after track-in, by
vehicle under --vehicles, and the tool starts when the last lot has arrived;
without it the lot rides the rails there without a vehicle.
--pre-dispatch (with --deliver-to-tool-bay) binds a lot at its move's start to
the tool of its group ready for it first and sends it to that tool's bay; only
that tool runs it, unless it fails or goes into a PM first.
--send-to-free-tool sends a lot to the bay of a free tool of its group when
none is free in the group's bay, and a free tool takes lots in its own bay
first, so fewer lots ride on after track-in.
--transport-min M makes every move take M minutes instead of the AMHS travel
time; --transport-offset O draws each move uniformly within M +/- O (SMT2020:
7.5 +/- 2.5).
--dispatch sets every tool group's dispatching rule (fifo, lifo, spt, edd, cr,
ls, lsm, cqt, winq; default: the spec's, else fifo).
--batch-policy look_ahead starts a batch that is not full at once unless waiting
for the lots due before the maximum wait takes fewer tool minutes per lot;
--look-ahead-steps N also counts lots up to N steps back on their route
(default 1: on their way or in process at the step before).
--batch-wait-weight W adds W tool minutes per lot-minute the lots wait for
the due ones (default 0: tool time only).
--layout-rows R gives them R rows of bays instead of as few as fit; best tries
every row count whose bays fit the cleanroom and keeps the shortest flow distance.
--format parquet writes events.parquet and sensors*.parquet instead of
events.jsonl and sensors*.csv (much smaller for large fabs).
--stream (with --format parquet) does not hold all events in memory: the simulator
writes them to a file, a second pass adds the alarms and computes the KPIs.
--alarms-apart writes the sensor alarms to alarms.parquet (alarms.jsonl) instead
of merging them into the events file; with --stream that saves the second pass.
--scene-hours puts only the first H hours into scene.json for the 3D viewer.
--vehicles simulates N AMHS vehicles: moves wait for a free one (vehicle contention).
--rail-blocking with --vehicles makes vehicles drive edge by edge and wait for
the ones ahead: a rail edge holds one vehicle per M metres.
--ports-on-line with --rail-blocking puts the ports on the main line: a vehicle
loading or unloading stops on the rail and the ones behind it wait.
--stocker adds a stocker before the first bay where lots start and ship.
--vehicle-accel lets vehicles speed up at A m/s² and slow down at D (default A)
from and to a standstill on every trip (an SMAT2022 workbook brings its own).
--bay-buffer lets a bay hold K lots per tool (queued or on their way): the others wait
in a buffer stocker, one in the middle of each AMHS lane, until a place frees.
--stocker-lots caps a stocker at N lots (a full one passes lots to the next
nearest); --stocker-handling gives its crane MIN minutes per store or retrieve,
--stocker-cranes N cranes (default 1). Lots go to the stocker where the cranes'
backlog plus the rail time to the bay is least. --hold-at-origin keeps such a
lot where it is (on the port of the tool it left) instead, without stockers;
--port-lots N then lets a tool's port hold N such lots: a tool with a full port
takes no job (BLOCKED) until one leaves.
--smat takes the bays, tool placements, stockers and OHT rails (intrabay
included) from a SMAT2022 workbook of the same model as SPEC.
--equipment replaces the spec's equipment types of the same ids by those in
the file (id -> equipment type, as tune-pm --out writes) after the capacity
plan: the tool counts stay as planned with the spec's.
--intrabay adds a rail down each bay's aisle with a load port per tool: lots
ride from the bay's port to the tool and back. --intrabay-vehicles N (with it
or --smat) gives each bay N vehicles of its own for those rides; lots wait for
a free one. --intrabay-blocking M makes them block each other on the intrabay
rails as --rail-blocking does on the main line (M metres a vehicle);
--intrabay-ports-on-line with it puts the load ports on the intrabay rail.
--single-track (with --rail-blocking) and --intrabay-single-track (with
--intrabay-blocking) make two-way rails one track: a vehicle enters a run of
two-way edges only when no oncoming vehicle holds it. --lanes N (with
--rail-blocking) and --intrabay-lanes N (with --intrabay-blocking) give every
edge N one-way lanes: N times the vehicles, and a vehicle loading on the line
is overtaken while a lane is free. --port-lanes N (with either) gives only
the edges where vehicles load at a port N lanes.

       wafertwin tune SPEC [--control workload|conwip] [--max-loss F] [--tolerance F] [--seeds N]
                           [--max-seeds K] [run options]

Searches the release-control limit (workload: --bottleneck-h, the default;
conwip: --conwip) that cuts the cycle time most while shipping at least 1 - F
(default 0.01) of the lots the line ships without control, by simulating only
(no outputs). It brackets the limit and bisects until the bracket is within
--tolerance (default 0.05, relative; CONWIP: one lot), printing each run, then
the tightest limit and the one of the shortest lead time (planned release to
ship). --seeds N runs every limit on N seeds (--seed and the next ones, in
parallel), compares their mean output and prints means ± 95 % intervals.
--max-seeds K (above N) compares a limit's output with the run without
control seed by seed and adds N seeds to both while the 95 % interval of the
difference holds the allowed loss, up to K.
--bottleneck picks the workload's group; other run options apply to
every run.

       wafertwin tune-pm SPEC [--types A,B] [--factors F,..] [--max-loss F] [--seeds N] [--max-seeds K]
                              [--min-gain F] [--passes N] [--confirm-seeds M] [--from-plan [--plan-group]]
                              [--max-stretch X] [--campaigns] [--objective cycle-time|shipped|shipped-first|worth[-lead]:W]
                              [--out EQUIPMENT.json] [run options]

Searches the equipment types' PM intervals (plans by time or wafers) for the
shortest mean cycle time that ships at least 1 - F (default 0.01) of the lots
the line ships with the PMs as given, by simulating only. Type by type (most PM
hours first; --types limits them), it multiplies the intervals by each factor
(default 0,0.5,0.75,1.5,2,3; 0 drops the plans) with the other types at their
best so far, and keeps the best factor if it cuts the cycle time by more than
--min-gain (relative, default 0); --passes N repeats the round (default 1).
--seeds N runs each trial on N seeds. The search keeps the least of many
noisy means, so its figures flatter the best: --confirm-seeds M runs the PMs
as given and the best again on M seeds after the search's. --max-seeds K
(above N) keeps a change only when it is clearly better seed by seed: the 95 %
interval of its cycle time minus the best's (same seeds) below -min gain,
its output within the loss; while unclear, N seeds more, up to K. --from-plan
first fits failures per type to a run with the PMs as given and plans each
type's interval (analytics plan_pm: the restoration of its most frequent plan,
its repair time); the planned factors are tried first and kept as a change
is, and the factors then multiply each type's planned one. --plan-group plans
for the shortest wait of each tool group's work in that run instead of one
tool's availability (PMs together unless --pm-stagger). --campaigns
scales the setup campaigns instead (the minimal runs of the setup changes
with one, rounded; 0 or below one run: no campaign; types by tools x setup
minutes), the PMs staying as given. --max-stretch X allows no PM interval
longer than X times the spec's: longer factors, and 0, are tried at X. --objective shipped keeps a change for the
lots it ships more (--min-gain relative to them) instead of the cycle time it
cuts: for lines where failures scrap lots (scrap_on_failure), whose cycle time
falls with every lot lost, or which cannot keep up. --objective shipped-first
looks at both: a change that clearly ships more is kept, one that clearly
ships fewer dropped, and one in between kept when it loses no lots on average
and clearly cuts the cycle time (at least two seeds). --objective worth:W
adds both up, an hour of cycle time as W lots (--min-gain relative to the
lots); worth-lead:W an hour of lead time, from the planned release. --out writes the tuned types as JSON
(id -> equipment type).

       wafertwin tune-joint SPEC [--control workload|conwip] [--types A,B] [--factors F,..]
                                 [--max-loss F] [--seeds N] [--max-seeds K] [--min-gain F]
                                 [--tolerance F] [--rounds R] [--confirm-seeds M] [--baseline-seeds B]
                                 [--from-plan [--plan-group]] [--max-stretch X] [--campaigns]
                                 [--objective cycle-time|shipped|shipped-first|worth[-lead]:W]
                                 [--worths W,.. [--worths-lead]] [--out EQUIPMENT.json] [run options]

Searches PM intervals (as tune-pm) and the release-control limit (as tune) in
turn: a round tunes the PMs at the limit found so far (none at first), then
the limit with those PMs. Every trial must ship on average 1 - F of the lots
the spec's PMs ship without control (the baseline), so the loss is not spent
twice. R rounds at most (default 2); a round that changes neither ends it.
Prints the baseline, each trial with its round, and the PMs and limit found.
--confirm-seeds M runs the baseline, the spec's PMs at the limit found and
the best again on M later seeds, with their paired differences.
--baseline-seeds B runs the baseline on at least B seeds (default: the most a
trial may get); trials are compared with it seed by seed.
--from-plan starts each round's PM search from PM plans fitted to a run at
the limit so far (as tune-pm --from-plan); --campaigns tunes the setup
campaigns instead of the PMs (as tune-pm --campaigns); --max-stretch X bounds
the PM intervals by the spec's over all rounds. --objective shipped
shipped-first or worth:W tunes the PMs for lots shipped (as tune-pm); the limit must then
keep 1 - F of the lots those PMs ship without control, not of the baseline's.
--worths 1,3,10 then finds, for an hour of cycle time worth each of these
lots, the PMs and the limit worth most (lots shipped more plus W for each hour
saved; F does not bound them; with --worths-lead each hour of lead time, from
the planned release, as a limit makes the lots wait before the line), and where they change the worth at which both
are level, with its 95 % interval.

       wafertwin downtime SPEC [--types A,B] [--causes pm,failures,setups] [--seeds N] [run options]

Prices each cause of downtime: takes the PMs (by time or wafers), the
failures or the setup times away from each equipment type in turn, and from
all types at once, and runs the line on the same N seeds (default 3). Prints per cause and type
the cycle time the cause adds and the lots it costs (paired by seed, 95 %
intervals), all types first, then most cycle time first. Each tool draws its
own random numbers, so the other tools see the same ones.

       wafertwin break-even SPEC [--types A,B [--together]] [--pm-factor F] [--objective cycle-time|shipped|worth[-lead]:W]
                                 [--seeds N] [--max-factor F] [--min-factor F] [--tolerance X]
                                 [--case NAME=EQUIPMENT.json]... [run options]

Finds how long the repairs of each equipment type must take on average for
its PMs to pay: runs the line with the PMs as given and without them (with
--pm-factor F their intervals times F) on the same N seeds (default 5) at
longer or shorter repairs until the better line changes. --together takes the
types as one, their repair times scaled alike. Compare a line with scrap or
near its capacity by --objective shipped. Prints the break-even repair time,
the repair times tried at which the seeds settle it, and the comparison as
given. Types whose PMs prevent nothing in the model are named without a run.
--case (repeatable) compares both lines once more with the equipment types of
a file (as --equipment, over it) at their own repair times, and says whether
the comparison as given holds in every case: with fit's EQUIPMENT.low.json and
EQUIPMENT.high.json, whether the log is long enough to decide.

       wafertwin improve SPEC [--types A,B] [--levers tool,setups:F,repairs:F,failures:F,scrap:F,pm:F,
                                                       split:N:H,merge:W:H,cover:G,alike]
                              [--combo TYPE=LEVER+TYPE=LEVER]... [--greedy N [--rerank K]]
                              [--cost [TYPE=]LEVER=C]... [--budget B] [--budgets B,.. [--price-factors F,..]]
                              [--worths W,.. [--worths-lead]]
                              [--tune workload|conwip [--max-loss X] [--tolerance X]]
                              [--base TYPE=LEVER+TYPE=LEVER] [--objective cycle-time|shipped|shipped-first|worth[-lead]:W]
                              [--seeds N [--max-seeds K]] [--confirm-seeds M]
                              [--refine N [--refine-seeds K]] [run options]

Weighs improvements: one tool more in each group of an equipment type (in
the bay of its last tool), or its setup times, mean repair time or PM
durations times F (without :F 0.5; setups may be 0; default: all four),
each type in turn, on the same N seeds (default 3). failures:F multiplies its
failure rate at every age (0: no failures), scrap:F the probability that a
failure scraps the job (scrap_on_failure). split:N:H does every PM in
N parts, each N times as often, for the same PM time plus H hours a part
(default 2 parts, 0 h). merge:W:H does a tool's PMs together: when one starts,
the other plans due, and shorter ones within the share W of their interval of
falling due, join it, each H hours shorter than alone (default 0.2, 0 h).
cover:G makes every PM include the work of the type's shorter ones, which then
count their interval from it and may run over it by the share G to wait for it
(default 0). alike makes the type's tools with models of their own (`tools`,
as fit --set-apart writes them) fail and be maintained like its others: what
mending them is worth. Prints per lever and type the cycle time it
saves and the lots it adds (paired by seed, 95 % intervals), most cycle time first. --combo (repeatable) pulls its levers together and
runs each part alone too: it prints the combination's gain, the sum of its
parts' and the difference (paired, 95 %: above 0 they help each other,
below 0 they overlap); without --types and --levers only the parts run alone.
--greedy N builds a set of at most N levers: those that save cycle time
clearly alone, most first, each pulled on top of the set so far and kept
only while it clearly saves more (paired against the set, 95 %). --cost
(repeatable; LEVER as tool, setups, or with its factor; TYPE= for one type,
the most specific wins) orders them by cycle time saved per cost instead;
every lever tried then needs a cost. Several factors of one lever (--levers
pm:0.75,pm:0.5,pm:0.25) are depths of one cut: a type gets one of them, a
deeper one takes the place and the cost of the shallower when what it saves
more clearly adds. --budget B skips a lever that would
spend more than B on the set. --budgets 4,10,20 builds a set for each of
them too, takes for each the best it can pay of all sets kept on the way, and prints what each gains and what it adds to the one before (on
the --confirm-seeds too): what more money buys. --price-factors 0.5,2 builds
these sets again with the costs of one kind of lever (tools, setups, repairs,
PMs) times each factor, one kind at a time, and prints per budget under how
many of the prices each lever is bought. --tune then searches the release limit (as
wafertwin tune, on the same seeds) on the line as given and with the set;
the set's limit must ship on each seed what the line as given ships without
control, less --max-loss (default 0.01) of its mean, so the gain goes to
lead time. --base pulls its levers first: the line as given is then the
spec's with them, and everything above is measured on it (the next
bottleneck behind a set already chosen). --objective shipped ranks the gains
and builds the set by lots shipped more instead of cycle time saved: with
--release-factor loading the line past what it ships, the capacity a lever
adds. shipped-first ranks the levers that clearly ship more by lots, then the
others by hours, and keeps a lever that clearly ships more, or whose lots are
not clear, no fewer in the mean, and whose cycle time is clearly shorter (at
least 2 seeds); with --cost the build tries them by hours saved per cost. Where
failures scrap lots, compare its set with the cycle-time one by lots
(load-curve). worth:W adds both up, an hour of cycle time as W lots (say what
an hour costs over what a lot earns), and ranks, tries per cost and keeps by
that sum. --worths 1,3,10 (with --greedy) builds a set within --budget for each
of these W, takes for each the best of all sets kept on the way, and prints it
with the W at which it and the set before are level (on the --confirm-seeds
too): for when W is not known. worth-lead:W and --worths-lead count hours of lead
time (from the planned release), which under release control is longer. --confirm-seeds M (with --greedy) stacks the kept levers again on
the M seeds after those, prints which clearly add there too, and what the set
without the others gains and loses. --refine N (with --greedy) then changes
the set at most N times: a lever goes, or is cut less deep for less cost, when
the set is not clearly worse without it; when none can go, one is traded or
added within the budget when that is clearly better. Prints every change tried
and the set it ends with against the greedy one (on the --confirm-seeds too);
--tune takes that set. --refine-seeds K (more than --seeds) runs a change that
only saves cost on K seeds before making it, those after the --confirm-seeds
added to the first ones, and drops it when the set is clearly worse there.
--max-seeds K (with --greedy) gives a step the build cannot decide N more
seeds at a time, up to K, and leaves the lever when it is still unclear; the
--confirm-seeds then come after K (--refine needs --refine-seeds of at least K).
--rerank K (with --greedy) runs the next K levers in line on top of the set
before each one after the first kept, and tries the one that adds most there
(per cost with --cost): levers on one bottleneck overlap, so their gains alone
may be the wrong order.

       wafertwin keep-up SPEC [--seeds N [--max-seeds K]] [--confirm-seeds M] [--from-h H] [--slack X]
                              [--step X] [--tolerance X]
                              [--max-factor F] [--min-factor F] [--base TYPE=LEVER+TYPE=LEVER] [run options]

Searches the largest factor on every product's wafer starts (default at most
1: the spec's plan) that the line keeps up with: the lots shipped from
--from-h (default half the horizon) to the horizon are at least 1 - --slack
(default 0.005) of those released in that time, means over --seeds (default
3). With --max-seeds K a factor whose 95 % interval holds 1 - --slack gets
--seeds more, up to K; the last line gives the largest factor that clearly
keeps up and the smallest that clearly does not. --confirm-seeds M runs the
factor found and the one that clearly keeps up on M later seeds. It steps down by --step (0.05) until a factor keeps
up, then bisects to --tolerance (0.01); the line, capacity plan and layout
stay as the spec (and --base) give them. Prints each factor's window and
the factor found.

       wafertwin load-curve SPEC [--line NAME=TYPE=LEVER+TYPE=LEVER]... [--factors F,..] [--seeds N]
                                 [--from-h H] [--slack X] [--base TYPE=LEVER+TYPE=LEVER]
                                 [--case NAME=EQUIPMENT.json]... [run options]

Compares lines at the same release plans: the line as given and each --line
(repeatable; its levers as improve's) at every factor on the wafer starts
(default 0.85,0.9,0.95,1), on the same N seeds (default 3). Prints per
factor and line the lots shipped from --from-h (default half the horizon) to
the horizon, their share of the lots released, their cycle time and the WIP
at the end, with the differences from the line as given (paired by seed,
95 % intervals). --base pulls its levers on every line first. --case
(repeatable) repeats it all with the equipment types of a file (as
--equipment, over it) and says per line whether it ships more, and is
quicker, in every case.

       wafertwin fit EVENTS [--then EVENTS]... [EVENTS [--then EVENTS]...]...
                            [--start-ages AGES.json]... [--in-use] [--service SERVICE.json]...
                            [--service-draft DRAFT.json] [--set-apart]
                            [--key-of MAP.json]... [--select [--criterion aic|bic] | --pm-clock stops|runs]
                            [--restoration R] [--restoration-of KEY=R]... [--major-mttr-of KEY=H]...
                            [--plan-group seen|together|staggered]
                            [--mttr-h H] [--pm-h H] [--plan-restoration R] [--plan-restoration-of KEY=R]...
                            [--alpha A]
                            [--cycles N] [--seed N] [--no-plan] [--out FIT.json]
                            [--spec SPEC --equipment-out EQUIPMENT.json [--equipment-range] [--with-plans]]

Fits a Weibull failure model with imperfect PM per tool group to an event
file (events.parquet, events.jsonl or a run's output folder): shape, scale,
restoration (fitted unless --restoration), 95 % intervals and the p-value
of wear-out, and plans each group's PM interval from the mean repair and PM
hours seen (or --mttr-h / --pm-h). --key-of maps tool id -> key (JSON
object; default: the id up to its last -); --pm-clock runs ages the tools
through PMs that restore nothing. --select chooses per group by AIC (or
--criterion bic: parameters x ln(failures) - 2 log-likelihood) among the
clock stopping or running through PMs, each with a fitted restoration or
restoration 0, and plans with the choice. --restoration-of KEY=R
(repeatable, also with --select) fixes one key's restoration: --select
then compares the two clocks at it, and plans with it. --plan-restoration R
(all keys) and --plan-restoration-of KEY=R (one, over it) plan a PM that
restores R instead (default: the known restoration, else the fit's, else 1).
--plan-group plans for the shortest wait of the work of a key's tools together
instead of one tool's availability, from their number, load and job hours in
the log: tools in a PM at the same time cost more than one after another.
Their PMs fall as in the log (seen: together where it warns so), together or
staggered (as with --pm-stagger). A tool set apart is planned alone.
With 8 or more repairs it compares those of the younger half of the failures
(hours of age since the tool was as good as new) with the older half's and
tests whether they take longer with age, as damage by wear does: plans and
break-even take one mean repair time and then undervalue the PMs. It can say
nothing about tools older than the oldest failure seen. From the same repairs
it fits their distribution and, where a few take several times as long, the
failures that damage the tool: probability, repair hours and the age they
start at (0: at any age). --major-mttr-of KEY=H (repeatable) gives the mean
hours of such a repair where they are known: only the probability and the
start age are fitted then, and a log without any still says how frequent they
can be at most. Several EVENTS (years, or fabs with the same types) are fitted
together, one model per key: a tool belongs to its log and counts as new at
its first event there. --then EVENTS (repeatable) carries on the log named
before it, as the next year of the same fab: its tools keep their age, and a
repair or PM under way goes on. Its minutes go on or count from 0 again; it is
refused when it overlaps the other or starts long after its end. A tool is new
where a log first shows it. A log that begins with tools in use needs their ages:
--start-ages AGES.json (tool id -> hours run since the last repair where the log
begins; once, or once per log), or --in-use for tools not in it: what they did up
to their first repair, or PM given a restoration of 1, is left out. Without either
it warns when the tools do not look new (p below --alpha over all keys). A tool
counts as running from its first event to the end of its log. --service
SERVICE.json (tool id -> an object of from_h and to_h, either may be left out; hours
on the log's clock; once, or once per log) says when it was installed, new, and taken
out. Tools without an event for unusually long before the end are listed;
--service-draft DRAFT.json writes them as taken out at their last event, with the times
given by --service, for you to look through: delete the tools that only stood idle and
give the file to --service. The fit itself does not use it. Several logs get a file each
(DRAFT.1.json, ..), and a file that is there already is left alone.
Tools that fail more often than the others of their key are listed, too; --set-apart gives each
a key of its own (KEY/TOOL), a fit and a PM plan, and fits and plans the others without them.
For each key it tests whether the logs fit one model,
by the failures each had against those expected, by their repair hours and by
how often and from what age failures damage the tool, and lists them where they do not (p below --alpha; expect that share of the keys
by chance). --key-of is given once, or once per log in their order. --out writes the fits and plans as JSON;
--equipment-out writes the equipment types of SPEC failing and repaired as
fitted (keys = type ids), for the option --equipment of the other commands. With
--set-apart, the tools set apart get models of their own in their type (one log;
with several their fits stay out of it). --with-plans gives types and
tools the PM intervals planned too, or no PMs by time where none pays.
--equipment-range writes EQUIPMENT.low.json and EQUIPMENT.high.json too, with
the major failures' probability and repair hours at the lower and upper end of
the 95 % interval of their product: cases for break-even and load-curve.

       wafertwin import WORKBOOK.xlsx [--out SPEC.json]

Converts an SMT2020 testbed workbook into a fab spec (default: WORKBOOK.json)
and prints what it does not model yet.

       wafertwin generate [--tool-types N] [--layers L] [--products P] [--wafer-starts W]
                          [--lot-size K] [--rows R] [--seed N] [--target-utilization U] [--out SPEC.json]

Writes a synthetic fab spec (default: fabspec.json): N tool groups (default 30,
at least 9) in nine process families, P products (3) with routes of L mask
layers (20), W wafer starts per month in all (40000), lots of K wafers (25).
The cleanroom fits the capacity plan at U (0.85), the default of `run`, in R
rows of bays (1; more rows need `run --solver bay-rows` or `bay-spine`).

       wafertwin schema [--out DIR] [--check]

Writes the JSON Schemas of the canonical objects into DIR (default: spec/schemas);
with --check, writes nothing and fails if DIR is out of date.";

/// `wafertwin schema`: write or check `spec/schemas/`.
fn schema(args: &[String]) -> ExitCode {
    let (mut dir, mut check) = (PathBuf::from("spec/schemas"), false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--check" => check = true,
            "--out" => match it.next() {
                Some(d) => dir = PathBuf::from(d),
                None => return usage_error("--out needs a value"),
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => return usage_error(&format!("unexpected argument {other:?}")),
        }
    }
    if check {
        let stale = wafertwin_core::schema::stale(&dir);
        if stale.is_empty() {
            return ExitCode::SUCCESS;
        }
        eprintln!("{} out of date, run `wafertwin schema`: {}", dir.display(), stale.join(", "));
        return ExitCode::FAILURE;
    }
    match wafertwin_core::schema::write(&dir) {
        Ok(n) => {
            println!("wrote {n} schemas to {}", dir.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {}: {e}", dir.display());
            ExitCode::FAILURE
        }
    }
}

/// `wafertwin import`: an SMT2020 workbook to a fab spec.
fn import(args: &[String]) -> ExitCode {
    let (mut book, mut out) = (None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => match it.next() {
                Some(d) => out = Some(PathBuf::from(d)),
                None => return usage_error("--out needs a value"),
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            s if s.starts_with('-') => return usage_error(&format!("unknown option {s}")),
            s if book.is_none() => book = Some(PathBuf::from(s)),
            s => return usage_error(&format!("unexpected argument {s:?}")),
        }
    }
    let Some(book) = book else { return usage_error("missing WORKBOOK") };
    let out = out.unwrap_or_else(|| book.with_extension("json"));
    let result = wafertwin_ingest::smt2020::read(&book).and_then(|import| {
        let text = serde_json::to_string_pretty(&import.spec)?
            + "
";
        std::fs::write(&out, text).map_err(|e| wafertwin_core::CoreError::io(&out, e))?;
        Ok(import.notes)
    });
    match result {
        Ok(notes) => {
            for n in notes {
                println!("{n}");
            }
            println!("wrote {}", out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `wafertwin generate`: a synthetic fab spec.
fn generate(args: &[String]) -> ExitCode {
    let mut p = wafertwin_ingest::synthetic::Params::default();
    let mut out = PathBuf::from("fabspec.json");
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            let bad = |e: &dyn std::fmt::Display| format!("{a}: {e}");
            match a.as_str() {
                "--tool-types" => p.tool_types = v()?.parse().map_err(|e| bad(&e))?,
                "--layers" => p.layers = v()?.parse().map_err(|e| bad(&e))?,
                "--products" => p.products = v()?.parse().map_err(|e| bad(&e))?,
                "--wafer-starts" => p.wafer_starts_per_month = v()?.parse().map_err(|e| bad(&e))?,
                "--lot-size" => p.lot_size = v()?.parse().map_err(|e| bad(&e))?,
                "--rows" => p.rows = v()?.parse().map_err(|e| bad(&e))?,
                "--seed" => p.seed = v()?.parse().map_err(|e| bad(&e))?,
                "--target-utilization" => p.target_utilization = v()?.parse().map_err(|e| bad(&e))?,
                "--out" => out = PathBuf::from(v()?),
                "-h" | "--help" => return Err(String::new()),
                other => return Err(format!("unexpected argument {other:?}")),
            }
        }
        Ok(())
    })();
    match parsed {
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
        Ok(()) => {}
    }
    let result = wafertwin_ingest::synthetic::generate(&p).and_then(|spec| {
        let text = serde_json::to_string_pretty(&spec)?
            + "
";
        std::fs::write(&out, text).map_err(|e| wafertwin_core::CoreError::io(&out, e))?;
        Ok(spec)
    });
    match result {
        Ok(spec) => {
            let steps: usize = spec["routes"]
                .as_array()
                .map_or(0, |r| r.iter().map(|r| r["steps"].as_array().map_or(0, Vec::len)).sum());
            println!(
                "wrote {}: {} tool groups, {} products, {steps} steps",
                out.display(),
                spec["equipment"].as_array().map_or(0, Vec::len),
                spec["products"].as_array().map_or(0, Vec::len)
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `wafertwin tune`: the release-control limit.
fn tune(args: &[String]) -> ExitCode {
    let mut tuning = Tuning::default();
    let mut rest = vec!["run".to_string()];
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            match a.as_str() {
                "--control" => {
                    tuning.control = match v()?.as_str() {
                        "workload" => Control::Workload,
                        "conwip" => Control::Conwip,
                        other => return Err(format!("--control: workload or conwip, not {other}")),
                    }
                }
                "--max-loss" => tuning.max_loss = v()?.parse().map_err(|e| format!("--max-loss: {e}"))?,
                "--tolerance" => tuning.tolerance = v()?.parse().map_err(|e| format!("--tolerance: {e}"))?,
                "--seeds" => tuning.seeds = v()?.parse().map_err(|e| format!("--seeds: {e}"))?,
                "--max-seeds" => tuning.max_seeds = v()?.parse().map_err(|e| format!("--max-seeds: {e}"))?,
                "--conwip" | "--bottleneck-h" => return Err(format!("{a}: tune searches it")),
                _ => rest.push(a.clone()),
            }
        }
        Ok(())
    })();
    let (spec, opts) = match parsed.and_then(|()| parse(&rest)) {
        Ok((spec, _, opts)) => (spec, opts),
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    let unit = match tuning.control {
        Control::Workload => "h",
        Control::Conwip => " lots",
    };
    let adaptive = tuning.max_seeds > tuning.seeds;
    let seeds_of = |n: usize| if adaptive { format!("  [{n} seeds]") } else { String::new() };
    let line = |t: &Trial| {
        // with several seeds: mean +/- the 95 % interval's half-width
        let pm = |ci: Option<f64>, digits: usize| ci.map_or(String::new(), |c| format!(" ±{c:.digits$}"));
        let h = |x: Option<f64>, ci| x.map_or("-".into(), |x| format!("{x:.1}{}", pm(ci, 1)));
        format!(
            "{:>12}  shipped {:>6}{}  cycle time {:>7} h  lead time {:>7} h  wip end {:>5}{}{}",
            t.limit.map_or("none".into(), |l| format!("{l:.1}{unit}")),
            t.shipped,
            pm(t.ci95(|r| Some(r.shipped as f64)), 0),
            h(t.cycle_time_h, t.ci95(|r| r.cycle_time_h)),
            h(t.lead_time_h, t.ci95(|r| r.lead_time_h)),
            t.wip_end,
            if t.feasible { "" } else { "  (ships too few)" },
            seeds_of(t.runs.len()),
        )
    };
    warn_of_overlaps(&spec, &opts, &[]);
    match tune_release_with(&spec, &opts, &tuning, &mut |t| println!("{}", line(t))) {
        Ok(tuned) => {
            match &tuned.tightest {
                Some(t) => println!("tightest limit: {}", line(t).trim_start()),
                None => println!("no limit ships enough"),
            }
            println!("shortest lead time: {}", line(&tuned.best).trim_start());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `wafertwin downtime`: what each cause of downtime costs.
fn downtime(args: &[String]) -> ExitCode {
    let mut options = wafertwin_cli::DowntimeOptions::default();
    let mut rest = vec!["run".to_string()];
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            let list = |s: String| s.split(',').filter(|x| !x.is_empty()).map(str::to_owned).collect::<Vec<_>>();
            match a.as_str() {
                "--types" => options.types = list(v()?),
                "--causes" => {
                    options.causes = list(v()?)
                        .iter()
                        .map(|x| x.parse().map_err(|e| format!("--causes: {e}")))
                        .collect::<Result<_, _>>()?;
                }
                "--seeds" => options.seeds = v()?.parse().map_err(|e| format!("--seeds: {e}"))?,
                _ => rest.push(a.clone()),
            }
        }
        Ok(())
    })();
    let (spec, opts) = match parsed.and_then(|()| parse(&rest)) {
        Ok((spec, _, opts)) => (spec, opts),
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    let pm = |ci: Option<f64>, digits: usize| ci.map_or(String::new(), |c| format!(" ±{c:.digits$}"));
    let line = |c: &wafertwin_cli::DowntimeCost| {
        format!(
            "{:>9} {:>24} {:>5} tools  cycle time {:>8} h  shipped {:>+7.1}{}",
            c.cause.name(),
            c.type_id.as_deref().unwrap_or("all types"),
            c.tools,
            c.cycle_time_h.map_or("-".into(), |x| format!("{x:+.1}{}", pm(c.cycle_time_ci95, 1))),
            c.shipped,
            pm(c.shipped_ci95, 1),
        )
    };
    let mut seen = 0usize;
    warn_of_overlaps(&spec, &opts, &[]);
    match wafertwin_cli::downtime_costs(&spec, &opts, &options, &mut |_| seen += 1) {
        Ok(d) => {
            println!(
                "as given: shipped {:.1}, cycle time {} h ({} seeds, {} cases)",
                d.shipped(),
                d.cycle_time_h().map_or("-".into(), |x| format!("{x:.1}")),
                d.baseline.len(),
                seen
            );
            for c in &d.costs {
                println!("{}", line(c));
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `NAME=EQUIPMENT.json` of the option `--case`.
fn case_of(text: &str) -> Result<wafertwin_cli::EquipmentCase, String> {
    let (name, path) = text.split_once('=').ok_or_else(|| format!("--case: NAME=EQUIPMENT.json, not {text:?}"))?;
    let read = std::fs::read_to_string(path).map_err(|e| format!("--case: {path}: {e}"))?;
    let types = equipment_from_json(&read).map_err(|e| format!("--case: {path}: {e}"))?;
    Ok((name.trim().to_string(), types))
}

/// What a comparison repeated in cases says.
fn verdict_text(v: wafertwin_cli::Verdict, better: &str, worse: &str) -> String {
    use wafertwin_cli::Verdict;
    match v {
        Verdict::Holds(true) => format!("holds in every case: {better}"),
        Verdict::Holds(false) => format!("holds in every case: {worse}"),
        Verdict::Depends => "depends on the case: narrow down what the cases differ in (a longer log)".into(),
        _ => "not settled in every case: more seeds, unless the lines are level there".into(),
    }
}

/// `wafertwin break-even`: how long repairs must take for the PMs to pay.
fn break_even(args: &[String]) -> ExitCode {
    use wafertwin_cli::{BreakEvenAt, BreakEvenOptions, BreakEvenTrial, Objective};
    let mut options = BreakEvenOptions::default();
    let mut rest = vec!["run".to_string()];
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            let number = |s: String| s.parse::<f64>().map_err(|e| format!("{a}: {e}"));
            match a.as_str() {
                "--types" => options.types = v()?.split(',').filter(|x| !x.is_empty()).map(str::to_owned).collect(),
                "--together" => options.together = true,
                "--pm-factor" => options.pm_factor = number(v()?)?,
                "--objective" => options.objective = v()?.parse().map_err(|e| format!("--objective: {e}"))?,
                "--seeds" => options.seeds = v()?.parse().map_err(|e| format!("--seeds: {e}"))?,
                "--max-factor" => options.max_factor = number(v()?)?,
                "--min-factor" => options.min_factor = number(v()?)?,
                "--tolerance" => options.tolerance = number(v()?)?,
                "--case" => options.cases.push(case_of(&v()?)?),
                _ => rest.push(a.clone()),
            }
        }
        Ok(())
    })();
    let (spec, opts) = match parsed.and_then(|()| parse(&rest)) {
        Ok((spec, _, opts)) => (spec, opts),
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    let (unit, digits) = if options.objective == Objective::CycleTime { ("h", 2) } else { ("lots", 1) };
    let pm = |ci: Option<f64>| ci.map_or(String::new(), |c| format!(" ±{c:.digits$}"));
    let gain = |t: &BreakEvenTrial| {
        t.gain.map_or("nothing shipped".into(), |g| format!("{g:+.digits$}{} {unit}", pm(t.gain_ci95)))
    };
    let mut progress = |types: &[String], t: &BreakEvenTrial| {
        let at = t.case.as_ref().map_or_else(|| format!("repairs x {:.3}", t.factor), |c| format!("case {c}"));
        eprintln!("{} {at}: fewer PMs {}", types.join("+"), gain(t));
    };
    warn_of_overlaps(&spec, &opts, &[]);
    match wafertwin_cli::break_even(&spec, &opts, &options, &mut progress) {
        Ok(found) => {
            for b in &found {
                let hours = |f: f64| {
                    let h: Vec<String> = b.mttr_h.iter().map(|h| format!("{:.1}", h * f)).collect();
                    format!("{} h", h.join("/"))
                };
                let at = match b.at {
                    BreakEvenAt::Factor(f) => format!("PMs pay from {} (x {f:.2})", hours(f)),
                    BreakEvenAt::Above(f) => format!("PMs pay at none up to {} (x {f:.2})", hours(f)),
                    BreakEvenAt::Below(f) => format!("PMs pay even at {} (x {f:.3})", hours(f)),
                    _ => "PMs prevent nothing in the model".to_string(),
                };
                println!("{:>24}  repair {}  {at}", b.types.join("+"), hours(1.0));
                let Some(now) = b.as_given() else { continue };
                let (from, to) = b.clear_between();
                let edge = |f: Option<f64>| f.map_or("none tried".into(), hours);
                println!(
                    "{:>24}  as given fewer PMs {}; clearly better up to {}, clearly worse from {}",
                    "",
                    gain(now),
                    edge(from),
                    edge(to)
                );
                for c in &b.cases {
                    println!("{:>24}  case {}: fewer PMs {}", "", c.case.as_deref().unwrap_or(""), gain(c));
                }
                if let Some(v) = b.verdict() {
                    println!("{:>24}  {}", "", verdict_text(v, "fewer PMs are better", "the PMs as given are better"));
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `wafertwin improve`: what a tool more or shorter setups gain.
fn improve(args: &[String]) -> ExitCode {
    let mut options = wafertwin_cli::ImproveOptions::default();
    let mut rest = vec!["run".to_string()];
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            let list = |s: String| s.split(',').filter(|x| !x.is_empty()).map(str::to_owned).collect::<Vec<_>>();
            match a.as_str() {
                "--types" => options.types = list(v()?),
                "--levers" => {
                    options.levers = list(v()?)
                        .iter()
                        .map(|x| x.parse().map_err(|e| format!("--levers: {e}")))
                        .collect::<Result<_, _>>()?;
                }
                "--combo" => {
                    options.combos.push(wafertwin_cli::parse_combo(&v()?).map_err(|e| format!("--combo: {e}"))?);
                }
                "--base" => options.base = wafertwin_cli::parse_combo(&v()?).map_err(|e| format!("--base: {e}"))?,
                "--objective" => options.objective = v()?.parse().map_err(|e| format!("--objective: {e}"))?,
                "--seeds" => options.seeds = v()?.parse().map_err(|e| format!("--seeds: {e}"))?,
                "--max-seeds" => options.max_seeds = v()?.parse().map_err(|e| format!("--max-seeds: {e}"))?,
                "--rerank" => options.rerank = v()?.parse().map_err(|e| format!("--rerank: {e}"))?,
                "--greedy" => options.greedy = v()?.parse().map_err(|e| format!("--greedy: {e}"))?,
                "--refine" => options.refine = v()?.parse().map_err(|e| format!("--refine: {e}"))?,
                "--refine-seeds" => {
                    options.refine_seeds = v()?.parse().map_err(|e| format!("--refine-seeds: {e}"))?;
                }
                "--confirm-seeds" => {
                    options.confirm_seeds = v()?.parse().map_err(|e| format!("--confirm-seeds: {e}"))?;
                }
                "--cost" => {
                    let s = v()?;
                    let (key, c) = s.rsplit_once('=').ok_or_else(|| format!("--cost: {s:?} is not [TYPE=]LEVER=C"))?;
                    let c: f64 = c.parse().map_err(|e| format!("--cost {s}: {e}"))?;
                    options.costs.insert(key.to_string(), c);
                }
                "--tune" => {
                    let control = match v()?.as_str() {
                        "workload" => wafertwin_cli::Control::Workload,
                        "conwip" => wafertwin_cli::Control::Conwip,
                        other => return Err(format!("--tune: workload or conwip, not {other}")),
                    };
                    options.tune.get_or_insert_with(wafertwin_cli::Tuning::default).control = control;
                }
                "--max-loss" => {
                    options.tune.get_or_insert_with(wafertwin_cli::Tuning::default).max_loss =
                        v()?.parse().map_err(|e| format!("--max-loss: {e}"))?;
                }
                "--tolerance" => {
                    options.tune.get_or_insert_with(wafertwin_cli::Tuning::default).tolerance =
                        v()?.parse().map_err(|e| format!("--tolerance: {e}"))?;
                }
                "--price-factors" => {
                    options.price_factors = list(v()?)
                        .iter()
                        .map(|x| x.parse().map_err(|e| format!("--price-factors {x}: {e}")))
                        .collect::<Result<_, _>>()?;
                }
                "--budgets" => {
                    options.budgets = list(v()?)
                        .iter()
                        .map(|x| x.parse().map_err(|e| format!("--budgets {x}: {e}")))
                        .collect::<Result<_, _>>()?;
                }
                "--worths" => {
                    options.worths = list(v()?)
                        .iter()
                        .map(|x| x.parse().map_err(|e| format!("--worths {x}: {e}")))
                        .collect::<Result<_, _>>()?;
                }
                "--worths-lead" => options.worths_lead = true,
                "--budget" => options.budget = Some(v()?.parse().map_err(|e| format!("--budget: {e}"))?),
                _ => rest.push(a.clone()),
            }
        }
        Ok(())
    })();
    let (spec, opts) = match parsed.and_then(|()| parse(&rest)) {
        Ok((spec, _, opts)) => (spec, opts),
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    let pm = |ci: Option<f64>| ci.map_or(String::new(), |c| format!(" ±{c:.1}"));
    let mut seen = 0usize;
    warn_of_overlaps(&spec, &opts, &options.base);
    match wafertwin_cli::improve_line(&spec, &opts, &options, &mut |_| seen += 1) {
        Ok(d) => {
            println!(
                "as given: shipped {:.1}, cycle time {} h ({} seeds, {} cases)",
                d.shipped(),
                d.cycle_time_h().map_or("-".into(), |x| format!("{x:.1}")),
                d.baseline.len(),
                seen
            );
            for g in &d.gains {
                println!(
                    "{:>12} {:>24} {:>5} tools  cycle time saved {:>8} h  shipped {:>+7.1}{}{}",
                    g.lever.name(),
                    g.type_id,
                    g.tools,
                    g.cycle_time_h.map_or("-".into(), |x| format!("{x:+.1}{}", pm(g.cycle_time_ci95))),
                    g.shipped,
                    pm(g.shipped_ci95),
                    g.worth.map_or(String::new(), |w| format!("  worth {w:+.1}{} lots", pm(g.worth_ci95))),
                );
            }
            for c in &d.combos {
                let parts: Vec<String> = c.parts.iter().map(|(t, l)| format!("{t}={}", l.name())).collect();
                let h = |x: Option<f64>, ci: Option<f64>| x.map_or("-".into(), |x| format!("{x:+.1}{}", pm(ci)));
                println!(
                    "combo {}: cycle time saved {} h, shipped {:+.1}{}; parts alone {} h, together minus parts {} h",
                    parts.join(" + "),
                    h(c.cycle_time_h, c.cycle_time_ci95),
                    c.shipped,
                    pm(c.shipped_ci95),
                    h(c.parts_cycle_time_h, None),
                    h(c.interaction_h, c.interaction_ci95),
                );
            }
            let h = |x: Option<f64>, ci: Option<f64>| x.map_or("-".into(), |x| format!("{x:+.1}{}", pm(ci)));
            let step = |what: &str, g: &wafertwin_cli::GreedyStep| {
                println!(
                    "{what} {}={}{}{}: adds {} h, {:+.1}{} lots{}; set saves {} h, shipped {:+.1}{}{}",
                    g.part.0,
                    g.part.1.name(),
                    g.replaces.map_or(String::new(), |l| format!(" instead of {}", l.name())),
                    g.cost.map_or(String::new(), |c| format!(" (cost {c})")),
                    h(g.added_h, g.added_ci95),
                    g.added_shipped,
                    pm(g.added_shipped_ci95),
                    g.added_worth.map_or(String::new(), |w| format!(", worth {w:+.1}{} lots", pm(g.added_worth_ci95))),
                    h(g.cycle_time_h, g.cycle_time_ci95),
                    g.shipped,
                    pm(g.shipped_ci95),
                    if options.max_seeds > options.seeds {
                        format!(" ({} seeds)", g.runs.len())
                    } else {
                        String::new()
                    },
                );
            };
            for g in &d.greedy {
                step(if g.kept { "greedy kept" } else { "greedy left" }, g);
            }
            if !options.costs.is_empty() {
                println!("greedy set costs {}", d.greedy_cost());
            }
            if let Some(c) = &d.confirmed {
                for g in &c.steps {
                    step(if g.kept { "confirmed" } else { "not confirmed" }, g);
                }
                let cost = if options.costs.is_empty() { String::new() } else { format!(", cost {}", c.cost()) };
                println!(
                    "{} of {} levers confirmed on {} later seeds{cost}",
                    c.steps.iter().filter(|g| g.kept).count(),
                    c.steps.len(),
                    c.baseline.len()
                );
                if let Some(t) = &c.trimmed {
                    println!(
                        "confirmed ones alone: save {} h, shipped {:+.1}{}; the others would add {} h, {:+.1}{} lots",
                        h(t.cycle_time_h, t.cycle_time_ci95),
                        t.shipped,
                        pm(t.shipped_ci95),
                        h(t.lost_h, t.lost_ci95),
                        t.lost_shipped,
                        pm(t.lost_shipped_ci95),
                    );
                }
            }
            if let Some(r) = &d.refined {
                let name = |p: &(String, wafertwin_cli::Lever)| format!("{}={}", p.0, p.1.name());
                let cost = |c: f64| if options.costs.is_empty() { String::new() } else { format!(" (cost {c})") };
                for x in &r.steps {
                    let what = match (&x.removed, &x.added) {
                        (Some(a), Some(b)) => format!("{} for {}", name(b), name(a)),
                        (Some(a), None) => format!("without {}", name(a)),
                        (None, b) => format!("with {}", b.as_ref().map_or(String::new(), name)),
                    };
                    let checked = x.checked.as_ref().map_or(String::new(), |c| {
                        format!(
                            "; on {} seeds {} h, {:+.1}{} lots",
                            c.runs.len(),
                            h(c.more_h, c.more_ci95),
                            c.more_shipped,
                            pm(c.more_shipped_ci95)
                        )
                    });
                    println!(
                        "refine {} {what}{}: {} h, {:+.1}{} lots{checked}",
                        if x.taken { "took" } else { "left" },
                        cost(x.cost),
                        h(x.gain.more_h, x.gain.more_ci95),
                        x.gain.more_shipped,
                        pm(x.gain.more_shipped_ci95),
                    );
                }
                println!(
                    "refined set{}: {}",
                    cost(r.cost),
                    if r.set.is_empty() {
                        "nothing".into()
                    } else {
                        r.set.iter().map(name).collect::<Vec<_>>().join("+")
                    }
                );
                let show = |what: &str, g: &wafertwin_cli::SetGain| {
                    println!(
                        "  {what}: saves {} h, shipped {:+.1}{}; more than the greedy set: {} h, {:+.1}{} lots",
                        h(g.cycle_time_h, g.cycle_time_ci95),
                        g.shipped,
                        pm(g.shipped_ci95),
                        h(g.more_h, g.more_ci95),
                        g.more_shipped,
                        pm(g.more_shipped_ci95),
                    );
                };
                show("search", &r.gain);
                if let Some(c) = &r.confirmed {
                    show("later seeds", c);
                }
            }
            for p in &d.curve {
                let set: Vec<String> = p.set.iter().map(|(t, l)| format!("{t}={}", l.name())).collect();
                println!(
                    "budget {} (cost {}{}): {}",
                    p.budget,
                    p.cost,
                    if p.own_build { "" } else { ", from another build" },
                    if set.is_empty() { "nothing".into() } else { set.join("+") }
                );
                let show = |what: &str, g: &wafertwin_cli::SetGain| {
                    println!(
                        "  {what}: saves {} h, shipped {:+.1}{}; more than the budget before: {} h, {:+.1}{} lots",
                        h(g.cycle_time_h, g.cycle_time_ci95),
                        g.shipped,
                        pm(g.shipped_ci95),
                        h(g.more_h, g.more_ci95),
                        g.more_shipped,
                        pm(g.more_shipped_ci95),
                    );
                };
                show("search", &p.gain);
                if let Some(c) = &p.confirmed {
                    show("later seeds", c);
                }
            }
            for (k, p) in d.worths.iter().enumerate() {
                let same = k > 0 && d.worths[k - 1].set == p.set;
                let set: Vec<String> = p.set.iter().map(|(t, l)| format!("{t}={}", l.name())).collect();
                println!(
                    "an hour worth {} lots (cost {}{}): {}",
                    p.worth,
                    p.cost,
                    if p.own_build { "" } else { ", from another build" },
                    match () {
                        () if same => "the same set".into(),
                        () if set.is_empty() => "nothing".into(),
                        () => set.join("+"),
                    }
                );
                let show = |what: &str, g: &wafertwin_cli::SetGain, value: Option<(f64, Option<f64>)>| {
                    println!(
                        "  {what}: saves {} h{}, shipped {:+.1}{}, worth {} lots{}",
                        h(g.cycle_time_h, g.cycle_time_ci95),
                        if g.lead_time_h == g.cycle_time_h {
                            String::new()
                        } else {
                            format!(" (lead time {} h)", h(g.lead_time_h, g.lead_time_ci95))
                        },
                        g.shipped,
                        pm(g.shipped_ci95),
                        value.map_or("-".into(), |(m, ci)| format!("{m:+.1}{}", pm(ci))),
                        if k == 0 || same {
                            String::new()
                        } else {
                            format!(
                                "; more than the set before: {} h, {:+.1}{} lots{}",
                                h(g.more_h, g.more_ci95),
                                g.more_shipped,
                                pm(g.more_shipped_ci95),
                                level_text(g)
                            )
                        },
                    );
                };
                show("search", &p.gain, p.value);
                if let Some(c) = &p.confirmed {
                    show("later seeds", c, p.confirmed_value);
                }
            }
            for p in &d.prices {
                for b in &p.curve {
                    let set: Vec<String> = b.set.iter().map(|(t, l)| format!("{t}={}", l.name())).collect();
                    println!(
                        "{} costs x {}, budget {} (cost {}{}): {}; saves {} h, shipped {:+.1}{}",
                        p.kind,
                        p.factor,
                        b.budget,
                        b.cost,
                        if b.own_build { "" } else { ", from another build" },
                        if set.is_empty() { "nothing".into() } else { set.join("+") },
                        h(b.gain.cycle_time_h, b.gain.cycle_time_ci95),
                        b.gain.shipped,
                        pm(b.gain.shipped_ci95),
                    );
                }
            }
            if !d.prices.is_empty() {
                let n = d.prices.len() + 1;
                for (i, b) in d.curve.iter().enumerate() {
                    println!("budget {}: bought under how many of {n} prices", b.budget);
                    for s in d.price_shares(i) {
                        let depths: Vec<String> = s.levers.iter().map(|(l, k)| format!("{} {k}", l.name())).collect();
                        println!("  {:>2} of {n}  {} {}: {}", s.cases, s.type_id, s.kind, depths.join(", "));
                    }
                }
            }
            if let Some(t) = &d.tuned {
                let show = |name: &str, x: &wafertwin_cli::Tuned| {
                    let f = |v: Option<f64>| v.map_or("-".into(), |v| format!("{v:.1}"));
                    let line = |what: &str, b: &wafertwin_cli::Trial| {
                        println!(
                            "tuned {name}, {what}: limit {}, shipped {}, cycle time {} h, lead time {} h",
                            b.limit.map_or("none".into(), |l| format!("{l:.1}")),
                            b.shipped,
                            f(b.cycle_time_h),
                            f(b.lead_time_h),
                        );
                    };
                    line(&format!("best of {} trials", x.trials.len()), &x.best);
                    if let Some(t) = &x.tightest {
                        line("tightest", t);
                    }
                };
                show("as given", &t.given);
                show("with the set", &t.with_set);
                let h = |x: Option<(f64, Option<f64>)>| x.map_or("-".into(), |(m, ci)| format!("{m:+.1}{}", pm(ci)));
                println!(
                    "tuned: lead time saved {} h, cycle time saved {} h",
                    h(t.lead_time_saved()),
                    h(t.cycle_time_saved())
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `wafertwin keep-up`: the release plan the line keeps up with.
fn keep_up(args: &[String]) -> ExitCode {
    let mut search = wafertwin_cli::KeepUp::default();
    let mut rest = vec!["run".to_string()];
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            let num = |v: String| v.parse::<f64>().map_err(|e| format!("{a}: {e}"));
            match a.as_str() {
                "--seeds" => search.seeds = v()?.parse().map_err(|e| format!("--seeds: {e}"))?,
                "--max-seeds" => search.max_seeds = v()?.parse().map_err(|e| format!("--max-seeds: {e}"))?,
                "--confirm-seeds" => {
                    search.confirm_seeds = v()?.parse().map_err(|e| format!("--confirm-seeds: {e}"))?
                }
                "--from-h" => search.from_h = Some(num(v()?)?),
                "--slack" => search.slack = num(v()?)?,
                "--step" => search.step = num(v()?)?,
                "--tolerance" => search.tolerance = num(v()?)?,
                "--max-factor" => search.max_factor = num(v()?)?,
                "--min-factor" => search.min_factor = num(v()?)?,
                "--base" => search.base = wafertwin_cli::parse_combo(&v()?).map_err(|e| format!("--base: {e}"))?,
                _ => rest.push(a.clone()),
            }
        }
        Ok(())
    })();
    let (spec, opts) = match parsed.and_then(|()| parse(&rest)) {
        Ok((spec, _, opts)) => (spec, opts),
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    let f = |v: Option<f64>| v.map_or("-".into(), |v| format!("{v:.1}"));
    let show = |t: &wafertwin_cli::RateTrial| {
        println!(
            "factor {:.4}: window released {:.1}, shipped {:.1} ({:.1}{} %, {} seeds), WIP {:+.1}, cycle time {} h, shipped in all {:.1}{}{}",
            t.factor,
            t.released(),
            t.shipped(),
            100.0 * t.ratio,
            t.ci95.map_or(String::new(), |h| format!(" +/- {:.1}", 100.0 * h)),
            t.runs.len(),
            t.wip_growth(),
            f(t.cycle_time_h()),
            t.shipped_total(),
            if t.keeps_up { "  keeps up" } else { "" },
            if t.clear || t.ci95.is_none() { "" } else { "  (unclear)" },
        );
    };
    warn_of_overlaps(&spec, &opts, &search.base);
    match wafertwin_cli::keep_up(&spec, &opts, &search, &mut |t| show(t)) {
        Ok(k) => {
            match k.factor {
                Some(x) => println!("keeps up with {x:.4} of the plan (window from {:.0} h)", k.from_h),
                None => {
                    println!("keeps up with no factor down to {} (window from {:.0} h)", search.min_factor, k.from_h)
                }
            }
            if search.seeds.max(search.max_seeds) > 1 {
                let f = |v: Option<f64>| v.map_or("none tried".into(), |v| format!("{v:.4}"));
                println!("clear at 95 %: keeps up with {}, does not with {}", f(k.clearly_kept()), f(k.clearly_over()));
            }
            if !k.confirmed.is_empty() {
                println!("on {} later seeds:", search.confirm_seeds);
                k.confirmed.iter().for_each(show);
                match k.confirmed_kept() {
                    Some(x) => println!("confirmed at 95 %: keeps up with {x:.4}"),
                    None => println!("confirmed at 95 %: no factor"),
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `wafertwin load-curve`: lines compared at the same release plans.
fn load_curve(args: &[String]) -> ExitCode {
    let mut curve = wafertwin_cli::LoadCurve::default();
    let mut rest = vec!["run".to_string()];
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            let num = |v: &str| v.trim().parse::<f64>().map_err(|e| format!("{a}: {e}"));
            match a.as_str() {
                "--line" => {
                    let v = v()?;
                    let (name, levers) = v.split_once('=').ok_or_else(|| format!("{a}: NAME=TYPE=LEVER, not {v:?}"))?;
                    let levers = wafertwin_cli::parse_combo(levers).map_err(|e| format!("{a} {name}: {e}"))?;
                    curve.lines.push((name.trim().to_string(), levers));
                }
                "--factors" => curve.factors = v()?.split(',').map(num).collect::<Result<_, _>>()?,
                "--seeds" => curve.seeds = v()?.parse().map_err(|e| format!("--seeds: {e}"))?,
                "--from-h" => curve.from_h = Some(num(&v()?)?),
                "--slack" => curve.slack = num(&v()?)?,
                "--case" => curve.cases.push(case_of(&v()?)?),
                "--base" => curve.base = wafertwin_cli::parse_combo(&v()?).map_err(|e| format!("--base: {e}"))?,
                _ => rest.push(a.clone()),
            }
        }
        Ok(())
    })();
    let (spec, opts) = match parsed.and_then(|()| parse(&rest)) {
        Ok((spec, _, opts)) => (spec, opts),
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    warn_of_line_overlaps(&spec, &opts, &curve);
    match wafertwin_cli::load_curve(&spec, &opts, &curve, &mut |l| {
        eprintln!("ran {}{}", l.name, l.case.as_ref().map_or(String::new(), |c| format!(" (case {c})")));
    }) {
        Ok(r) => {
            let ci = |d: Option<wafertwin_cli::Paired>| match d {
                None => String::new(),
                Some((m, None)) => format!(" ({m:+.1})"),
                Some((m, Some(h))) => format!(" ({m:+.1} +/- {h:.1})"),
            };
            let less = |d: Option<wafertwin_cli::Paired>| ci(d.map(|(m, h)| (-m, h)));
            println!("window from {:.0} h, {} seeds; in brackets: against the line as given", r.from_h, curve.seeds);
            for (i, f) in curve.factors.iter().enumerate() {
                println!("factor {f:.4}: released {:.1}", r.lines[0].points[i].trial.released());
                for l in &r.lines {
                    let (p, t) = (&l.points[i], &l.points[i].trial);
                    let wip = t.runs.iter().map(|r| r.wip_end as f64).sum::<f64>() / t.runs.len() as f64;
                    println!(
                        "  {}: shipped {:.1}{}, {:.1}{} % of released, cycle time {} h{}, WIP {wip:.1}{}, \
                         {:.1} failures{}{}, PMs {:.0} h{}, repairs {:.0} h{}{}",
                        l.name,
                        t.shipped(),
                        ci(p.added_shipped),
                        100.0 * t.ratio,
                        t.ci95.map_or(String::new(), |h| format!(" +/- {:.1}", 100.0 * h)),
                        t.cycle_time_h().map_or("-".into(), |v| format!("{v:.1}")),
                        less(p.saved_cycle_time_h),
                        less(p.saved_wip),
                        t.failures(),
                        ci(p.added_failures),
                        if r.lines.iter().any(|l| l.points[i].trial.major_failures() > 0.0) {
                            format!(" ({:.1} major)", t.major_failures())
                        } else {
                            String::new()
                        },
                        t.pm_h(),
                        less(p.saved_pm_h),
                        t.down_h(),
                        less(p.saved_down_h),
                        if r.lines.iter().any(|l| l.points[i].trial.scrapped() > 0.0) {
                            format!(", scrapped {:.1}{}", t.scrapped(), ci(p.added_scrapped))
                        } else {
                            String::new()
                        },
                    );
                }
                for (k, l) in r.lines.iter().enumerate().skip(1) {
                    for c in r.cases.iter().filter(|c| c.name == l.name) {
                        let p = &c.points[i];
                        println!(
                            "  {}, case {}: shipped {:.1}{}, cycle time {} h{}",
                            c.name,
                            c.case.as_deref().unwrap_or(""),
                            p.trial.shipped(),
                            ci(p.added_shipped),
                            p.trial.cycle_time_h().map_or("-".into(), |v| format!("{v:.1}")),
                            less(p.saved_cycle_time_h),
                        );
                    }
                    if let Some(v) = r.verdict(k, i, |p| p.added_shipped) {
                        println!("  {}, lots: {}", l.name, verdict_text(v, "it ships more", "it ships fewer"));
                    }
                    if let Some(v) = r.verdict(k, i, |p| p.saved_cycle_time_h) {
                        println!("  {}, cycle time: {}", l.name, verdict_text(v, "it is shorter", "it is longer"));
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `wafertwin fit`: failure models and PM plans from an event file.
fn fit(args: &[String]) -> ExitCode {
    let mut run = wafertwin_cli::FitRun::default();
    let (mut events, mut key_of, mut out) = (Vec::<PathBuf>::new(), Vec::<PathBuf>::new(), None::<PathBuf>);
    let mut carries_on = Vec::<bool>::new();
    let (mut start_ages, mut in_use, mut service) = (Vec::<PathBuf>::new(), false, Vec::<PathBuf>::new());
    let (mut spec, mut equipment_out, mut draft) = (None::<PathBuf>, None::<PathBuf>, None::<PathBuf>);
    let (mut criterion, mut range, mut with_plans) = (false, false, false);
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            let num = |v: String| v.parse::<f64>().map_err(|e| format!("{a}: {e}"));
            let share = |r: f64| {
                if (0.0..=1.0).contains(&r) { Ok(r) } else { Err(format!("{a}: {r} not in [0, 1]")) }
            };
            let hours = |h: f64| if h >= 0.0 { Ok(h) } else { Err(format!("{a}: {h} is negative")) };
            match a.as_str() {
                "--then" => {
                    if events.is_empty() {
                        return Err("--then follows the EVENTS it carries on".into());
                    }
                    events.push(PathBuf::from(v()?));
                    carries_on.push(true);
                }
                "--key-of" => key_of.push(PathBuf::from(v()?)),
                "--start-ages" => start_ages.push(PathBuf::from(v()?)),
                "--in-use" => in_use = true,
                "--set-apart" => run.set_apart = true,
                "--service" => service.push(PathBuf::from(v()?)),
                "--service-draft" => draft = Some(PathBuf::from(v()?)),
                "--pm-clock" => {
                    run.fit.pm_clock = wafertwin_cli::pm_clock_of(&v()?).map_err(|e| format!("{a}: {e}"))?
                }
                "--restoration" => run.fit.restoration = Some(share(num(v()?)?)?),
                "--restoration-of" => {
                    let v = v()?;
                    let (key, r) = v.rsplit_once('=').ok_or_else(|| format!("{a}: KEY=R, not {v:?}"))?;
                    run.fit.restorations.insert(key.to_string(), share(num(r.to_string())?)?);
                }
                "--major-mttr-of" => {
                    let v = v()?;
                    let (key, h) = v.rsplit_once('=').ok_or_else(|| format!("{a}: KEY=H, not {v:?}"))?;
                    let h = num(h.to_string())?;
                    if !(h > 0.0 && h.is_finite()) {
                        return Err(format!("{a}: {h} hours"));
                    }
                    run.fit.major_mttr_h.insert(key.to_string(), h);
                }
                "--plan-restoration" => run.plan_restoration = Some(share(num(v()?)?)?),
                "--plan-restoration-of" => {
                    let v = v()?;
                    let (key, r) = v.rsplit_once('=').ok_or_else(|| format!("{a}: KEY=R, not {v:?}"))?;
                    run.plan_restorations.insert(key.to_string(), share(num(r.to_string())?)?);
                }
                "--plan-group" => {
                    run.plan_group = Some(match v()?.as_str() {
                        "seen" => wafertwin_cli::GroupPms::Seen,
                        "together" => wafertwin_cli::GroupPms::Together,
                        "staggered" => wafertwin_cli::GroupPms::Staggered,
                        other => return Err(format!("{a}: seen, together or staggered, not {other}")),
                    })
                }
                "--mttr-h" => run.mttr_h = Some(hours(num(v()?)?)?),
                "--pm-h" => run.pm_h = Some(hours(num(v()?)?)?),
                "--alpha" => run.alpha = num(v()?)?,
                "--cycles" => {
                    run.cycles = v()?.parse().map_err(|e| format!("{a}: {e}"))?;
                    if run.cycles == 0 {
                        return Err("--cycles must be at least 1".into());
                    }
                }
                "--seed" => run.seed = v()?.parse().map_err(|e| format!("{a}: {e}"))?,
                "--no-plan" => run.plan = false,
                "--select" => run.select = true,
                "--criterion" => {
                    run.criterion = match v()?.as_str() {
                        "aic" => wafertwin_analytics::Criterion::Aic,
                        "bic" => wafertwin_analytics::Criterion::Bic,
                        other => return Err(format!("--criterion: aic or bic, not {other}")),
                    };
                    criterion = true;
                }
                "--out" => out = Some(PathBuf::from(v()?)),
                "--spec" => spec = Some(PathBuf::from(v()?)),
                "--equipment-range" => range = true,
                "--with-plans" => with_plans = true,
                "--equipment-out" => equipment_out = Some(PathBuf::from(v()?)),
                "-h" | "--help" => return Err(String::new()),
                s if s.starts_with('-') => return Err(format!("unknown option {s}")),
                s => {
                    events.push(PathBuf::from(s));
                    carries_on.push(false);
                }
            }
        }
        if events.is_empty() {
            return Err("missing EVENTS".into());
        }
        if key_of.len() > 1 && key_of.len() != events.len() {
            return Err(format!("--key-of: {} maps for {} logs (one, or one per log)", key_of.len(), events.len()));
        }
        if start_ages.len() > 1 && start_ages.len() != events.len() {
            let (n, logs) = (start_ages.len(), events.len());
            return Err(format!("--start-ages: {n} files for {logs} logs (one, or one per log)"));
        }
        if service.len() > 1 && service.len() != events.len() {
            let (n, logs) = (service.len(), events.len());
            return Err(format!("--service: {n} files for {logs} logs (one, or one per log)"));
        }
        // the draft may hold what somebody made of an earlier one
        if let Some(p) = draft_files(draft.as_ref(), &carries_on).iter().find(|p| p.exists()) {
            return Err(format!("--service-draft: {} is there already", p.display()));
        }
        if criterion && !run.select {
            return Err("--criterion needs --select".into());
        }
        if run.plan_group.is_some() && !run.plan {
            return Err("--plan-group needs plans: not with --no-plan".into());
        }
        if spec.is_some() != equipment_out.is_some() {
            return Err("--spec and --equipment-out go together".into());
        }
        if range && equipment_out.is_none() {
            return Err("--equipment-range needs --equipment-out".into());
        }
        if with_plans && (equipment_out.is_none() || !run.plan) {
            return Err("--with-plans needs --equipment-out, and not --no-plan".into());
        }
        if run.select && (run.fit.restoration.is_some() || run.fit.pm_clock != wafertwin_analytics::PmClock::Stops) {
            return Err("--select chooses the PM clock and restoration: not with --pm-clock or --restoration".into());
        }
        Ok(())
    })();
    match parsed {
        Ok(()) => {}
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    }
    type Drafts = Vec<std::collections::BTreeMap<String, wafertwin_analytics::Service>>;
    let result = (|| -> Result<(wafertwin_cli::Fitted, Drafts), Box<dyn std::error::Error + Send + Sync>> {
        let maps = key_of
            .iter()
            .map(|p| {
                let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))
            })
            .collect::<Result<Vec<std::collections::BTreeMap<String, String>>, String>>()?;
        let ages = start_ages
            .iter()
            .map(|p| {
                let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
                let ages: std::collections::BTreeMap<String, f64> =
                    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))?;
                match ages.iter().find(|(_, a)| !(**a >= 0.0 && a.is_finite())) {
                    Some((tool, a)) => Err(format!("{}: age of {tool}: {a} h", p.display())),
                    None => Ok(ages),
                }
            })
            .collect::<Result<Vec<_>, String>>()?;
        let served = service
            .iter()
            .map(|p| {
                let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
                let served: std::collections::BTreeMap<String, wafertwin_analytics::Service> =
                    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))?;
                match served.iter().find(|(_, s)| !s.is_valid()) {
                    Some((tool, _)) => Err(format!("{}: {tool}: from_h must be below to_h", p.display())),
                    None => Ok(served),
                }
            })
            .collect::<Result<Vec<_>, String>>()?;
        type Names = std::collections::BTreeSet<String>;
        let mut unseen: Vec<Names> = ages.iter().map(|a| a.keys().cloned().collect()).collect();
        let mut unserved: Vec<Names> = served.iter().map(|a| a.keys().cloned().collect()).collect();
        // the service files of the logs joined into the last one
        let mut joined = Vec::<usize>::new();
        let mut logs = Vec::<wafertwin_analytics::FailureLog>::with_capacity(events.len());
        for (i, path) in events.iter().enumerate() {
            let log = wafertwin_cli::read_failure_log(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let log = match maps.get(if maps.len() == 1 { 0 } else { i }) {
                Some(m) => log.keyed(m.clone()),
                None => log,
            };
            let log = if in_use { log.in_use() } else { log };
            let at = if ages.len() == 1 { 0 } else { i };
            let log = match ages.get(at) {
                Some(a) => {
                    unseen[at].retain(|tool| !log.has(tool));
                    log.aged(a.clone())
                }
                None => log,
            };
            let at = if served.len() == 1 { 0 } else { i };
            let log = match served.get(at) {
                Some(s) => log.serving(s.clone()),
                None => log,
            };
            let log = if carries_on[i] {
                let before = logs.pop().expect("a log before --then");
                before.then(log).map_err(|e| format!("{}: {e}", path.display()))?
            } else {
                joined.clear();
                log
            };
            // a tool may be gone in the year its file is given with
            joined.extend((at < served.len()).then_some(at));
            joined.iter().for_each(|&f| unserved[f].retain(|tool| !log.has(tool)));
            logs.push(log);
        }
        let (files, names) = (start_ages.iter().chain(&service), unseen.iter().chain(&unserved));
        if let Some((p, tool)) = files.zip(names).find_map(|(p, u)| Some((p, u.first()?))) {
            return Err(format!("{}: no tool {tool:?} in the events", p.display()).into());
        }
        let fitted = wafertwin_cli::fit_logs(&logs, None, &run)?;
        let drafts = wafertwin_analytics::service_draft(&logs, &fitted.silent);
        Ok((fitted, drafts))
    })();
    let (fitted, drafts) = match result {
        Ok(f) => f,
        Err(e) => {
            eprintln!("wafertwin: {e}");
            return ExitCode::FAILURE;
        }
    };
    let of = if fitted.logs > 1 { format!(" in {} logs", fitted.logs) } else { String::new() };
    println!("{} events over {:.1} h{of}", fitted.events, fitted.span_h);
    let f2 = |x: Option<f64>, d: usize| x.map_or("-".into(), |x| format!("{x:.d$}"));
    let ci = |c: Option<[f64; 2]>| c.map_or(String::new(), |[a, b]| format!(" [{a:.2}, {b:.2}]"));
    for k in &fitted.keys {
        let (f, d) = (&k.fit, &k.down);
        println!(
            "{:>24} {:>4} tools {:>5} failures  shape {}{}  scale {} h  restoration {}{}  ageing p {}{}",
            f.key,
            f.tools,
            f.failures,
            f2(f.shape, 2),
            ci(f.shape_ci95),
            f2(f.scale_h, 0),
            f2(f.restoration, 2),
            ci(f.restoration_ci95),
            f.ageing_p.map_or("-".into(), |p| format!("{p:.3}")),
            k.chosen.as_ref().map_or(String::new(), |c| {
                let clock = match c.pm_clock {
                    wafertwin_analytics::PmClock::Stops => "stops",
                    _ => "runs",
                };
                let r = c.fixed_restoration.map_or(String::new(), |r| format!(", r = {r}"));
                format!("  [clock {clock}{r}]")
            }),
        );
        if f.failures_left_out > 0 {
            println!("{:>24} {:>5} failures left out: the tool's age is not known", "", f.failures_left_out);
        }
        let plan = match &k.plan {
            Some(p) => {
                let every = p.every_h.map_or(String::new(), |h| format!(" every {h:.0} h"));
                format!(
                    "plan {:?}{every}, availability {} (without PM {})",
                    p.advice,
                    f2(p.availability, 4),
                    f2(p.availability_without, 4)
                ) + &p.group.map_or(String::new(), |g| {
                    let wait = |w: Option<f64>| w.map_or("no end".into(), |w| format!("{w:.2} h"));
                    format!(
                        "; {} tools, load {:.2}, PMs {}: wait {} (without PM {})",
                        g.tools,
                        g.load,
                        if g.together { "together" } else { "spread" },
                        wait(p.wait_h),
                        wait(p.wait_h_without)
                    )
                })
            }
            None if run.plan && d.mttr_h.is_none() && run.mttr_h.is_none() => {
                "no plan (no repair seen: --mttr-h)".into()
            }
            None if run.plan => "no plan (no PM seen: --pm-h)".into(),
            None => String::new(),
        };
        println!(
            "{:>24} {:>5} repairs {} h, {} PMs {} h  {plan}",
            "",
            d.repairs,
            f2(d.mttr_h, 2),
            d.pms,
            f2(d.pm_h, 2)
        );
        if let Some(a) = &f.agreement {
            let differ = |p: Option<f64>| p.is_some_and(|p| p < run.alpha);
            let p = |p: Option<f64>| p.map_or("-".into(), |p| format!("{p:.4}"));
            let apart = [a.failures_p, a.repairs_p, a.majors_p].into_iter().any(differ);
            println!(
                "{:>24} {} logs, are they alike: failures p {}, repair hours p {}{}{}",
                "",
                a.logs.len(),
                p(a.failures_p),
                p(a.repairs_p),
                a.majors_p.map_or(String::new(), |p| format!(", major failures p {p:.4}")),
                if apart { "  they differ: fit them apart" } else { "" }
            );
            if apart {
                for l in &a.logs {
                    println!(
                        "{:>28} {}: {} failures, {:.1} expected, {} repairs {} h{}",
                        "",
                        events[l.log].display(),
                        l.failures,
                        l.expected_failures,
                        l.repairs,
                        f2(l.mttr_h, 2),
                        match (l.majors, l.youngest_major_h) {
                            (Some(n), Some(a)) => format!(", {n} major from {a:.0} h of age"),
                            (Some(_), None) => ", none major".into(),
                            _ => String::new(),
                        }
                    );
                }
            }
        }
        if let Some(s) = f.tool_spread.as_ref().filter(|s| s.p < run.alpha) {
            println!(
                "{:>24} the tools do not fail alike (p {:.4}): rates +/- {:.0} %, shape of a single tool {:.2} [{:.2}, {:.2}]{}",
                "",
                s.p,
                100.0 * s.spread,
                s.shape,
                s.shape_ci95[0],
                s.shape_ci95[1],
                f.restoration.map_or(String::new(), |_| format!(", restoration {:.2}", s.restoration))
            );
        }
        if let Some(r) = &f.repair_age {
            let note =
                if r.p < run.alpha { "  longer with age: PMs prevent more than the mean repair says" } else { "" };
            println!(
                "{:>24} repairs {:.1} h below {:.0} h of age, {:.1} h above (oldest {:.0} h), p {:.4}{note}",
                "", r.younger_h, r.split_h, r.older_h, r.oldest_h, r.p
            );
        }
        if let Some((r, m)) = f.repairs.as_ref().and_then(|r| Some((r, r.major.as_ref()?))) {
            let from = m
                .from_age_ci95
                .map_or("at any age".into(), |[a, b]| format!("from {:.0} h of age [{a:.0}, {b:.0}]", m.from_age_h));
            let ([pa, pb], [ha, hb]) = (m.probability_ci95, m.mttr_ci95);
            let of = if ha == hb { "(given)".into() } else { format!("[{ha:.0}, {hb:.0}]") };
            println!(
                "{:>24} about {:.0} major failures: {:.1} % [{:.1}, {:.1}] {from}, repair {:.0} h {of}, else {:.1} h",
                "",
                m.failures,
                100.0 * m.probability,
                100.0 * pa,
                100.0 * pb,
                m.mttr_h,
                r.mttr_h
            );
        } else if let Some(h) = run.fit.major_mttr_h.get(f.base_key()) {
            println!(
                "{:>24} major repairs of {h} h not told apart: fewer than 8 repairs, or the usual ones over a third as long",
                ""
            );
        }
    }
    if let Some(p) = fitted.start_p.filter(|&p| p < run.alpha) {
        let mut keys: Vec<(f64, &str)> =
            fitted.keys.iter().filter_map(|k| Some((k.fit.start_p?, k.fit.key.as_str()))).collect();
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        let most: Vec<&str> = keys.iter().filter(|k| k.0 < run.alpha).take(5).map(|k| k.1).collect();
        println!(
            "warning: the tools were taken as new where the logs begin, but look in use before (p {p:.4}{}{}): \
             shapes may come out wrong; give their ages (--start-ages) or leave out the time before their first \
             repair (--in-use)",
            if most.is_empty() { "" } else { ", most " },
            most.join(", ")
        );
    }
    if !fitted.silent.is_empty() {
        println!(
            "warning: {} tools show no event for long before their log ends, but count as running to its end; \
             give the hour they were taken out at (--service{}), if they were:",
            fitted.silent.len(),
            if draft.is_some() { "" } else { "; --service-draft writes a file to start from" }
        );
        // all of them when somebody is to decide on each
        let shown = if draft.is_some() { fitted.silent.len() } else { 10 };
        for s in fitted.silent.iter().take(shown) {
            let of = if drafts.len() > 1 { format!(" in log {}", s.log + 1) } else { String::new() };
            println!(
                "{:>24} silent for {:.0} h since hour {:.0} (before for {:.0} h at most){of}",
                s.tool, s.silent_h, s.last_h, s.longest_h
            );
        }
        if fitted.silent.len() > shown {
            println!("{:>24} and {} more", "", fitted.silent.len() - shown);
        }
    }
    if let Some(p) = draft.as_ref().filter(|_| fitted.silent.is_empty()) {
        println!("no tool fell silent: {} not written", p.display());
    } else {
        let files = draft_files(draft.as_ref(), &carries_on);
        for (p, times) in files.iter().zip(&drafts) {
            let text = serde_json::to_string_pretty(times).expect("service times serialize");
            if let Err(e) = std::fs::write(p, text + "\n") {
                eprintln!("wafertwin: {}: {e}", p.display());
                return ExitCode::FAILURE;
            }
            println!("wrote {} ({} tools)", p.display(), times.len());
        }
        if !files.is_empty() {
            // one file, or one per log: a log that carries on gets that of the log before
            let mut of = 0;
            let per_log: Vec<String> = carries_on
                .iter()
                .map(|&on| {
                    of += usize::from(!on);
                    format!("--service {}", files[of - 1].display())
                })
                .collect();
            let options = if files.len() == 1 { per_log[0].clone() } else { per_log.join(" ") };
            println!("delete the tools that only stood idle from it, then fit again with {options}");
        }
    }
    if !fitted.often.is_empty() {
        println!(
            "{} tools fail more often than the others of their key{}:",
            if run.set_apart { fitted.often.len().to_string() } else { format!("warning: {}", fitted.often.len()) },
            if run.set_apart { " and are fitted apart" } else { "; --set-apart fits and plans them apart" }
        );
        for f in fitted.often.iter().take(10) {
            let t = &f.share;
            println!(
                "{:>24} {} failures, {:.1} expected{}, p {:.1e}",
                t.tool,
                t.failures,
                t.expected_failures,
                t.times.map_or(String::new(), |x| format!(", {x:.1} times the others' rate")),
                t.p
            );
        }
        if fitted.often.len() > 10 {
            println!("{:>24} and {} more", "", fitted.often.len() - 10);
        }
    }
    let advice = "the plans here are for one tool at a time and do not count it";
    for line in wafertwin_cli::overlap_lines(&fitted.pm_overlaps, advice) {
        println!("{line}");
    }
    if let Some(p) = out {
        let text = serde_json::to_string_pretty(&fitted).expect("fits serialize");
        if let Err(e) = std::fs::write(&p, text + "\n") {
            eprintln!("wafertwin: {}: {e}", p.display());
            return ExitCode::FAILURE;
        }
        println!("wrote {}", p.display());
    }
    if let (Some(spec), Some(p)) = (spec, equipment_out) {
        use wafertwin_analytics::Bound;
        let mut files = vec![(p.clone(), Bound::Fitted)];
        if range {
            files.extend([(p.with_extension("low.json"), Bound::Low), (p.with_extension("high.json"), Bound::High)]);
        }
        for (p, bound) in files {
            let written = wafertwin_cli::fitted_equipment(&spec, &fitted, run.alpha, bound).and_then(|eq| {
                let eq = if with_plans { wafertwin_cli::planned_equipment(&eq, &fitted) } else { eq };
                let text = serde_json::to_string_pretty(&eq)?;
                std::fs::write(&p, text + "\n").map_err(|e| format!("{}: {e}", p.display()))?;
                Ok((eq.len(), eq.values().map(|e| e.tools.len()).sum::<usize>()))
            });
            match written {
                Ok((n, tools)) => {
                    let own =
                        if tools > 0 { format!(", {tools} tools with models of their own") } else { String::new() };
                    println!("wrote {} ({n} equipment types{own})", p.display());
                    if with_plans && bound == Bound::Fitted {
                        println!(
                            "the PMs are planned for one tool at a time: run them with --pm-stagger, or a group's tools \
                             come due together"
                        );
                    }
                }
                Err(e) => {
                    eprintln!("wafertwin: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
    }
    ExitCode::SUCCESS
}

/// The files of `--service-draft`, one per log (those that carry another on
/// belong to it).
fn draft_files(draft: Option<&PathBuf>, carries_on: &[bool]) -> Vec<PathBuf> {
    let logs = carries_on.iter().filter(|on| !**on).count();
    match draft {
        None => Vec::new(),
        Some(p) if logs == 1 => vec![p.clone()],
        Some(p) => (1..=logs).map(|i| p.with_extension(format!("{i}.json"))).collect(),
    }
}

/// `wafertwin tune-pm`: the PM intervals.
fn tune_pms(args: &[String]) -> ExitCode {
    let mut tuning = PmTuning::default();
    let mut out: Option<PathBuf> = None;
    let mut rest = vec!["run".to_string()];
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            let list = |s: String| s.split(',').filter(|x| !x.is_empty()).map(str::to_owned).collect::<Vec<_>>();
            match a.as_str() {
                "--types" => tuning.types = list(v()?),
                "--factors" => {
                    tuning.factors = list(v()?)
                        .iter()
                        .map(|x| x.parse().map_err(|e| format!("--factors: {x}: {e}")))
                        .collect::<Result<_, _>>()?;
                }
                "--max-loss" => tuning.max_loss = v()?.parse().map_err(|e| format!("--max-loss: {e}"))?,
                "--seeds" => tuning.seeds = v()?.parse().map_err(|e| format!("--seeds: {e}"))?,
                "--max-seeds" => tuning.max_seeds = v()?.parse().map_err(|e| format!("--max-seeds: {e}"))?,
                "--min-gain" => tuning.min_gain = v()?.parse().map_err(|e| format!("--min-gain: {e}"))?,
                "--passes" => tuning.passes = v()?.parse().map_err(|e| format!("--passes: {e}"))?,
                "--confirm-seeds" => {
                    tuning.confirm_seeds = v()?.parse().map_err(|e| format!("--confirm-seeds: {e}"))?;
                }
                "--from-plan" => tuning.from_plan = true,
                "--plan-group" => tuning.plan_group = true,
                "--max-stretch" => {
                    tuning.max_stretch = Some(v()?.parse().map_err(|e| format!("--max-stretch: {e}"))?);
                }
                "--campaigns" => tuning.knob = Knob::Campaigns,
                "--objective" => tuning.objective = v()?.parse().map_err(|e| format!("--objective: {e}"))?,
                "--out" => out = Some(PathBuf::from(v()?)),
                _ => rest.push(a.clone()),
            }
        }
        Ok(())
    })();
    let (spec, opts) = match parsed.and_then(|()| parse(&rest)) {
        Ok((spec, _, opts)) => (spec, opts),
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    let adaptive = tuning.max_seeds > tuning.seeds;
    let seeds_of = |n: usize| if adaptive { format!("  [{n} seeds]") } else { String::new() };
    let line = |t: &PmTrial| {
        let pm = |ci: Option<f64>, digits: usize| ci.map_or(String::new(), |c| format!(" ±{c:.digits$}"));
        let name = match &t.changed {
            Some((id, f)) => format!("{id} x {}", (f * 1000.0).round() / 1000.0),
            None if t.planned => "planned".into(),
            None => "as given".into(),
        };
        format!(
            "{:>28}  shipped {:>6}{}  cycle time {:>7} h{}{}",
            name,
            t.shipped,
            pm(t.ci95(|r| Some(r.shipped as f64)), 0),
            t.cycle_time_h.map_or("-".into(), |x| format!("{x:.1}{}", pm(t.ci95(|r| r.cycle_time_h), 1))),
            if t.feasible { "" } else { "  (ships too few)" },
            seeds_of(t.runs.len()),
        )
    };
    warn_of_overlaps(&spec, &opts, &[]);
    match tune_pm(&spec, &opts, &tuning, &mut |t| println!("{}", line(t))) {
        Ok(tuned) => {
            for (id, p) in &tuned.plans {
                let every = p.every_h.map_or(String::new(), |h| format!(" every {h} h"));
                let a = p.availability.map_or("-".into(), |a| format!("{a:.3}"));
                let w = p.availability_without.map_or("-".into(), |a| format!("{a:.3}"));
                let rate = tuned.wafers_per_h.get(id).map_or(String::new(), |r| format!(", {r:.1} wafers/h"));
                println!("plan {id}: {:?}{every}, availability {a} (without PM {w}){rate}", p.advice);
            }
            let changed: Vec<String> =
                tuned.best.factors.iter().filter(|f| *f.1 != 1.0).map(|(id, f)| format!("{id} x {:.3}", f)).collect();
            println!(
                "best: {} -> shipped {}, cycle time {} h",
                if changed.is_empty() { "as given".into() } else { changed.join(", ") },
                tuned.best.shipped,
                tuned.best.cycle_time_h.map_or("-".into(), |x| format!("{x:.1}"))
            );
            if let Some((given, best)) = &tuned.confirmed {
                println!("on {} other seeds:", given.runs.len());
                println!("{}", line(given));
                println!("{}", line(best));
                if let Some((d, hw)) = paired_difference(&given.runs, &best.runs, |r| r.cycle_time_h) {
                    let hw = hw.map_or(String::new(), |h| format!(" ±{h:.1}"));
                    println!("{:>28}  cycle time {d:+.1}{hw} h (seed by seed)", "best - as given");
                }
                if let Some((d, hw)) = paired_difference(&given.runs, &best.runs, |r| Some(r.shipped as f64)) {
                    let hw = hw.map_or(String::new(), |h| format!(" ±{h:.0}"));
                    println!("{:>28}  shipped {d:+.0}{hw} lots (seed by seed)", "best - as given");
                }
            }
            if let Some(path) = out {
                let text = serde_json::to_string_pretty(&tuned.equipment).expect("equipment serializes");
                if let Err(e) = std::fs::write(&path, text + "\n") {
                    eprintln!("wafertwin: {}: {e}", path.display());
                    return ExitCode::FAILURE;
                }
                println!("wrote {}", path.display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Warns before lines are compared: as [`warn_of_overlaps`] of the line as given,
/// then of the groups that come together in only one of two lines compared.
fn warn_of_line_overlaps(spec: &std::path::Path, opts: &Options, curve: &wafertwin_cli::LoadCurve) {
    if opts.pm_window_h.is_some() {
        return; // together on purpose
    }
    let lines = wafertwin_cli::curve_pm_overlaps(spec, opts, curve).unwrap_or_default();
    if let Some(given) = lines.first() {
        print_overlaps(&given.overlaps, opts);
    }
    let end = if opts.pm_stagger { "" } else { "; the comparison may not hold once --pm-stagger spreads them" };
    for l in &lines {
        let case = l.case.as_ref().map_or(String::new(), |c| format!(" (case {c})"));
        let there = if l.name == wafertwin_cli::AS_GIVEN { "without the case" } else { "in the line as given" };
        for (groups, where_) in
            [(&l.only_here, format!("here and not {there}")), (&l.only_there, format!("{there} and not here"))]
        {
            if !groups.is_empty() {
                let more = if groups.len() > 10 { format!(" and {} more", groups.len() - 10) } else { String::new() };
                let named = groups.iter().take(10).map(String::as_str).collect::<Vec<_>>().join(", ");
                eprintln!("warning: {}{case}: PMs on many tools at once {where_}: {named}{more}{end}", l.name);
            }
        }
    }
}

/// Warns before a search or comparison on a line (with the levers of `base`
/// pulled) whose tools do their PMs at the same time. A line that cannot be run
/// is for the search to tell.
fn warn_of_overlaps(spec: &std::path::Path, opts: &Options, base: &[(String, wafertwin_cli::Lever)]) {
    if opts.pm_window_h.is_some() {
        return; // together on purpose
    }
    print_overlaps(&wafertwin_cli::line_pm_overlaps(spec, opts, base).unwrap_or_default(), opts);
}

fn print_overlaps(overlaps: &[wafertwin_analytics::PmOverlap], opts: &Options) {
    let advice = if opts.pm_stagger {
        "although their phases were spread at the start"
    } else {
        "what is found here may not hold once --pm-stagger spreads them"
    };
    for line in wafertwin_cli::overlap_lines(overlaps, advice) {
        eprintln!("{line}");
    }
}

fn usage_error(e: &str) -> ExitCode {
    eprintln!("wafertwin: {e}\n\n{USAGE}");
    ExitCode::from(2)
}

fn parse(args: &[String]) -> Result<(PathBuf, PathBuf, Options), String> {
    let mut opts = Options::default();
    let (mut spec, mut out) = (None, None);
    let mut it = args.iter();
    match it.next().map(String::as_str) {
        Some("run") => {}
        Some("-h" | "--help") | None => return Err(String::new()),
        Some(other) => return Err(format!("unknown command {other:?}")),
    }
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or_else(|| format!("{name} needs a value"));
        let num = |name: &str, v: String| v.parse::<f64>().map_err(|e| format!("{name}: {e}"));
        match a.as_str() {
            "--out" => out = Some(PathBuf::from(value(a)?)),
            "--horizon-h" => opts.horizon_h = num(a, value(a)?)?,
            "--sensor-period-min" => opts.sensor_period_min = num(a, value(a)?)?,
            "--target-utilization" => opts.target_utilization = num(a, value(a)?)?,
            "--seed" => opts.seed = value(a)?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--no-failures" => opts.failures = false,
            "--stocker" => opts.stocker = true,
            "--intrabay" => opts.intrabay = true,
            "--intrabay-vehicles" => {
                opts.intrabay_vehicles = value(a)?.parse().map_err(|e| format!("--intrabay-vehicles: {e}"))?;
            }
            "--ports-on-line" => opts.ports_on_line = true,
            "--intrabay-blocking" => opts.intrabay_blocking_m = Some(num(a, value(a)?)?),
            "--intrabay-ports-on-line" => opts.intrabay_ports_on_line = true,
            "--single-track" => opts.single_track = true,
            "--intrabay-single-track" => opts.intrabay_single_track = true,
            "--port-lanes" => {
                opts.port_lanes = Some(value(a)?.parse().map_err(|e| format!("--port-lanes: {e}"))?);
            }
            "--lanes" => opts.lanes = value(a)?.parse().map_err(|e| format!("--lanes: {e}"))?,
            "--intrabay-lanes" => {
                opts.intrabay_lanes = value(a)?.parse().map_err(|e| format!("--intrabay-lanes: {e}"))?;
            }
            "--bay-buffer" => opts.bay_buffer = Some(value(a)?.parse().map_err(|e| format!("--bay-buffer: {e}"))?),
            "--stocker-lots" => opts.stocker_lots = value(a)?.parse().map_err(|e| format!("--stocker-lots: {e}"))?,
            "--stocker-handling" => opts.stocker_handling_min = num(a, value(a)?)?,
            "--hold-at-origin" => opts.hold_at_origin = true,
            "--stream" => opts.stream = true,
            "--alarms-apart" => opts.alarms_apart = true,
            "--reserve-ahead" => opts.reserve_ahead = true,
            "--pm-stagger" => opts.pm_stagger = true,
            "--pm-window" => {
                let h: f64 = value("--pm-window")?.parse().map_err(|e| format!("--pm-window: {e}"))?;
                if !(h > 0.0 && h.is_finite()) {
                    return Err("--pm-window must be above 0".into());
                }
                opts.pm_window_h = Some(h);
            }
            "--release-factor" => opts.release_factor = num(a, value(a)?)?,
            "--deliver-to-tool-bay" => opts.deliver_to_tool_bay = true,
            "--send-to-free-tool" => opts.send_to_free_tool = true,
            "--pre-dispatch" => opts.pre_dispatch = true,
            "--vehicle-accel" => opts.vehicle_accel_m_s2 = Some(num(a, value(a)?)?),
            "--vehicle-decel" => opts.vehicle_decel_m_s2 = Some(num(a, value(a)?)?),
            "--transport-min" => opts.transport_min = Some(num(a, value(a)?)?),
            "--transport-offset" => opts.transport_offset_min = num(a, value(a)?)?,
            "--smat" => opts.smat = Some(PathBuf::from(value(a)?)),
            "--equipment" => {
                let path = value(a)?;
                let text = std::fs::read_to_string(&path).map_err(|e| format!("--equipment: {path}: {e}"))?;
                opts.equipment = equipment_from_json(&text).map_err(|e| format!("--equipment: {path}: {e}"))?;
            }
            "--port-lots" => opts.port_lots = value(a)?.parse().map_err(|e| format!("--port-lots: {e}"))?,
            "--stocker-cranes" => {
                opts.stocker_cranes = value(a)?.parse().map_err(|e| format!("--stocker-cranes: {e}"))?
            }
            "--solver" => opts.solver = value(a)?,
            "--layout-rows" => opts.layout_rows = Some(value(a)?),
            "--dispatch" => opts.dispatch_rule = Some(value(a)?),
            "--conwip" => opts.conwip = Some(value(a)?.parse().map_err(|e| format!("--conwip: {e}"))?),
            "--bottleneck-h" => {
                opts.bottleneck_h = Some(value(a)?.parse().map_err(|e| format!("--bottleneck-h: {e}"))?)
            }
            "--bottleneck" => opts.bottleneck = Some(value(a)?),
            "--batch-policy" => {
                opts.batch_policy = match value(a)?.as_str() {
                    "max_wait" | "max-wait" => wafertwin_core::BatchPolicy::MaxWait,
                    "look_ahead" | "look-ahead" => wafertwin_core::BatchPolicy::LookAhead,
                    other => return Err(format!("--batch-policy: max_wait or look_ahead, not {other}")),
                }
            }
            "--batch-wait-weight" => opts.batch_wait_weight = num(a, value(a)?)?,
            "--look-ahead-steps" => {
                opts.look_ahead_steps = value(a)?.parse().map_err(|e| format!("--look-ahead-steps: {e}"))?;
            }
            "--rail-blocking" => opts.rail_blocking_m = Some(num(a, value(a)?)?),
            "--scene-hours" => opts.scene_hours = Some(num(a, value(a)?)?),
            "--vehicles" => opts.vehicles = Some(value(a)?.parse().map_err(|e| format!("--vehicles: {e}"))?),
            "--format" => {
                opts.format = match value(a)?.as_str() {
                    "text" | "jsonl" | "csv" => Format::Text,
                    "parquet" => Format::Parquet,
                    other => return Err(format!("--format: expected text or parquet, got {other:?}")),
                }
            }
            "--layout" => {
                let path = value(a)?;
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
                opts.layout = Some(wafertwin_core::from_json(&text).map_err(|e| format!("{path}: {e}"))?);
            }
            "-h" | "--help" => return Err(String::new()),
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s if spec.is_none() => spec = Some(PathBuf::from(s)),
            s => return Err(format!("unexpected argument {s:?}")),
        }
    }
    if opts.intrabay_vehicles > 0 && !opts.intrabay && opts.smat.is_none() {
        return Err("--intrabay-vehicles needs --intrabay or --smat".into());
    }
    if opts.vehicle_decel_m_s2.is_some() && opts.vehicle_accel_m_s2.is_none() {
        return Err("--vehicle-decel needs --vehicle-accel".into());
    }
    if [opts.vehicle_accel_m_s2, opts.vehicle_decel_m_s2].iter().flatten().any(|&x| x.is_nan() || x <= 0.0) {
        return Err("--vehicle-accel and --vehicle-decel must be positive".into());
    }
    if opts.intrabay_blocking_m.is_some() && opts.intrabay_vehicles == 0 {
        return Err("--intrabay-blocking needs --intrabay-vehicles".into());
    }
    if opts.single_track && opts.rail_blocking_m.is_none() {
        return Err("--single-track needs --rail-blocking".into());
    }
    if opts.lanes == 0 || opts.intrabay_lanes == 0 {
        return Err("--lanes and --intrabay-lanes must be at least 1".into());
    }
    if opts.batch_wait_weight.is_nan() || opts.batch_wait_weight < 0.0 {
        return Err("--batch-wait-weight must be at least 0".into());
    }
    if opts.batch_wait_weight > 0.0 && opts.batch_policy != wafertwin_core::BatchPolicy::LookAhead {
        return Err("--batch-wait-weight needs --batch-policy look_ahead".into());
    }
    if opts.look_ahead_steps == 0 {
        return Err("--look-ahead-steps must be at least 1".into());
    }
    if opts.look_ahead_steps > 1 && opts.batch_policy != wafertwin_core::BatchPolicy::LookAhead {
        return Err("--look-ahead-steps needs --batch-policy look_ahead".into());
    }
    if opts.port_lanes == Some(0) {
        return Err("--port-lanes must be at least 1".into());
    }
    if opts.port_lanes.is_some() && opts.rail_blocking_m.is_none() && opts.intrabay_blocking_m.is_none() {
        return Err("--port-lanes needs --rail-blocking or --intrabay-blocking".into());
    }
    if opts.lanes > 1 && opts.rail_blocking_m.is_none() {
        return Err("--lanes needs --rail-blocking".into());
    }
    if opts.intrabay_lanes > 1 && opts.intrabay_blocking_m.is_none() {
        return Err("--intrabay-lanes needs --intrabay-blocking".into());
    }
    if opts.intrabay_single_track && opts.intrabay_blocking_m.is_none() {
        return Err("--intrabay-single-track needs --intrabay-blocking".into());
    }
    if opts.intrabay_ports_on_line && opts.intrabay_blocking_m.is_none() {
        return Err("--intrabay-ports-on-line needs --intrabay-blocking".into());
    }
    if opts.ports_on_line && opts.rail_blocking_m.is_none() {
        return Err("--ports-on-line needs --rail-blocking".into());
    }
    let spec = spec.ok_or("missing SPEC")?;
    let out = out.unwrap_or_else(|| spec.parent().unwrap_or(".".as_ref()).join("out"));
    Ok((spec, out, opts))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("schema") => return schema(&args[1..]),
        Some("import") => return import(&args[1..]),
        Some("generate") => return generate(&args[1..]),
        Some("tune") => return tune(&args[1..]),
        Some("tune-pm") => return tune_pms(&args[1..]),
        Some("tune-joint") => return tune_joints(&args[1..]),
        Some("downtime") => return downtime(&args[1..]),
        Some("break-even") => return break_even(&args[1..]),
        Some("improve") => return improve(&args[1..]),
        Some("fit") => return fit(&args[1..]),
        Some("load-curve") => return load_curve(&args[1..]),
        Some("keep-up") => return keep_up(&args[1..]),
        _ => {}
    }
    let (spec, out, opts) = match parse(&args) {
        Ok(p) => p,
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    match run_example(&spec, &out, &opts) {
        Ok(summary) => {
            for line in report(&summary) {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Where a set is level with the one before (", level at ..."; empty when
/// they do not trade lots for hours).
fn level_text(g: &wafertwin_cli::SetGain) -> String {
    g.level.map_or(String::new(), |w| {
        let sure = if g.level_settled() { "" } else { ", not settled" };
        let range = match g.level_ci95 {
            Some((low, Some(high))) if low > 0.0 => format!(" (95 %: {low:.1} to {high:.1})"),
            Some((_, Some(high))) => format!(" (95 %: up to {high:.1})"),
            Some((low, None)) if low > 0.0 => format!(" (95 %: {low:.1} or more)"),
            Some(_) => " (95 %: any)".into(),
            None => String::new(),
        };
        format!(", level at {w:.1} lots an hour{sure}{range}")
    })
}

/// `wafertwin tune-joint`: PM intervals and the release-control limit in turn.
fn tune_joints(args: &[String]) -> ExitCode {
    let mut tuning = JointTuning::default();
    let mut out: Option<PathBuf> = None;
    let mut rest = vec!["run".to_string()];
    let mut it = args.iter();
    let parsed: Result<(), String> = (|| {
        while let Some(a) = it.next() {
            let mut v = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
            let list = |s: String| s.split(',').filter(|x| !x.is_empty()).map(str::to_owned).collect::<Vec<_>>();
            let num = |s: String| s.parse::<f64>().map_err(|e| format!("{a}: {e}"));
            let int = |s: String| s.parse::<u32>().map_err(|e| format!("{a}: {e}"));
            match a.as_str() {
                "--control" => {
                    tuning.release.control = match v()?.as_str() {
                        "workload" => Control::Workload,
                        "conwip" => Control::Conwip,
                        other => return Err(format!("--control: workload or conwip, not {other}")),
                    }
                }
                "--types" => tuning.pm.types = list(v()?),
                "--factors" => {
                    tuning.pm.factors = list(v()?).into_iter().map(num).collect::<Result<_, _>>()?;
                }
                "--max-loss" => tuning.release.max_loss = num(v()?)?,
                "--seeds" => {
                    let n = int(v()?)?;
                    tuning.pm.seeds = n;
                    tuning.release.seeds = n;
                }
                "--max-seeds" => {
                    let n = int(v()?)?;
                    tuning.pm.max_seeds = n;
                    tuning.release.max_seeds = n;
                }
                "--min-gain" => tuning.pm.min_gain = num(v()?)?,
                "--tolerance" => tuning.release.tolerance = num(v()?)?,
                "--rounds" => tuning.rounds = int(v()?)?,
                "--confirm-seeds" => tuning.confirm_seeds = int(v()?)?,
                "--baseline-seeds" => tuning.baseline_seeds = int(v()?)?,
                "--from-plan" => tuning.pm.from_plan = true,
                "--plan-group" => tuning.pm.plan_group = true,
                "--max-stretch" => tuning.pm.max_stretch = Some(num(v()?)?),
                "--campaigns" => tuning.pm.knob = Knob::Campaigns,
                "--objective" => tuning.pm.objective = v()?.parse().map_err(|e| format!("--objective: {e}"))?,
                "--worths" => tuning.worths = list(v()?).into_iter().map(num).collect::<Result<_, _>>()?,
                "--worths-lead" => tuning.worths_lead = true,
                "--out" => out = Some(PathBuf::from(v()?)),
                "--conwip" | "--bottleneck-h" => return Err(format!("{a}: tune-joint searches it")),
                _ => rest.push(a.clone()),
            }
        }
        Ok(())
    })();
    let (spec, opts) = match parsed.and_then(|()| parse(&rest)) {
        Ok((spec, _, opts)) => (spec, opts),
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    let unit = match tuning.release.control {
        Control::Workload => "h",
        Control::Conwip => " lots",
    };
    let adaptive = tuning.release.max_seeds > tuning.release.seeds;
    let seeds_of = |n: usize| if adaptive { format!("  [{n} seeds]") } else { String::new() };
    let pm = |ci: Option<f64>, digits: usize| ci.map_or(String::new(), |c| format!(" ±{c:.digits$}"));
    let release_line = |t: &Trial| {
        let h = |x: Option<f64>, ci| x.map_or("-".into(), |x| format!("{x:.1}{}", pm(ci, 1)));
        format!(
            "{:>28}  shipped {:>6}{}  cycle time {:>7} h  lead time {:>7} h{}{}",
            t.limit.map_or("no control".into(), |l| format!("limit {l:.1}{unit}")),
            t.shipped,
            pm(t.ci95(|r| Some(r.shipped as f64)), 0),
            h(t.cycle_time_h, t.ci95(|r| r.cycle_time_h)),
            h(t.lead_time_h, t.ci95(|r| r.lead_time_h)),
            if t.feasible { "" } else { "  (ships too few)" },
            seeds_of(t.runs.len()),
        )
    };
    let pm_line = |t: &PmTrial| {
        format!(
            "{:>28}  shipped {:>6}{}  cycle time {:>7} h{}{}",
            t.changed.as_ref().map_or("PMs so far".into(), |(id, f)| format!("{id} x {f}")),
            t.shipped,
            pm(t.ci95(|r| Some(r.shipped as f64)), 0),
            t.cycle_time_h.map_or("-".into(), |x| format!("{x:.1}{}", pm(t.ci95(|r| r.cycle_time_h), 1))),
            if t.feasible { "" } else { "  (ships too few)" },
            seeds_of(t.runs.len()),
        )
    };
    let mut report = |t: JointTrial<'_>| match t {
        JointTrial::Baseline(t) => println!("baseline {}", release_line(t).trim_start()),
        JointTrial::Pm(r, t) => println!("round {} pm {}", r + 1, pm_line(t)),
        JointTrial::Release(r, t) => println!("round {} release {}", r + 1, release_line(t)),
        JointTrial::WorthPm(w, t) => println!("worth {w} pm {}", pm_line(t)),
        JointTrial::WorthRelease(w, t) => println!("worth {w} release {}", release_line(t)),
        _ => {}
    };
    warn_of_overlaps(&spec, &opts, &[]);
    match tune_joint(&spec, &opts, &tuning, &mut report) {
        Ok(tuned) => {
            let changed: Vec<String> = tuned
                .rounds
                .iter()
                .enumerate()
                .filter_map(|(i, r)| Some((i, r.pm.as_ref()?)))
                .flat_map(|(i, p)| {
                    p.best
                        .factors
                        .iter()
                        .filter(|f| *f.1 != 1.0)
                        .map(move |(id, f)| format!("{id} x {f} (round {})", i + 1))
                })
                .collect();
            println!("target: {:.0} lots shipped on average", tuned.target_shipped);
            println!(
                "PMs (a round's factors on the intervals before it): {}",
                if changed.is_empty() { "as given".into() } else { changed.join(", ") }
            );
            println!("baseline: {}", release_line(&tuned.baseline).trim_start());
            println!("best:     {}", release_line(&tuned.best).trim_start());
            if let Some(c) = &tuned.confirmed {
                println!("on {} other seeds:", c.baseline.runs.len());
                println!("baseline:    {}", release_line(&c.baseline).trim_start());
                println!("limit alone: {}", release_line(&c.limit_alone).trim_start());
                println!("best:        {}", release_line(&c.best).trim_start());
                for (name, t) in [("limit alone", &c.limit_alone), ("best", &c.best)] {
                    for (what, f) in [("cycle time", 0), ("lead time", 1)] {
                        let figure = |r: &wafertwin_cli::Run| if f == 0 { r.cycle_time_h } else { r.lead_time_h };
                        if let Some((d, hw)) = paired_difference(&c.baseline.runs, &t.runs, figure) {
                            let hw = hw.map_or(String::new(), |h| format!(" ±{h:.1}"));
                            println!("{name:>11} - baseline: {what} {d:+.1}{hw} h (seed by seed)");
                        }
                    }
                    if let Some((d, hw)) = paired_difference(&c.baseline.runs, &t.runs, |r| Some(r.shipped as f64)) {
                        let hw = hw.map_or(String::new(), |h| format!(" ±{h:.0}"));
                        println!("{name:>11} - baseline: shipped {d:+.0}{hw} lots (seed by seed)");
                    }
                }
            }
            for (k, p) in tuned.worths.iter().enumerate() {
                let same = k > 0 && {
                    let b = &tuned.worths[k - 1];
                    b.limit == p.limit && b.equipment == p.equipment
                };
                let limit = p.limit.map_or("no release control".into(), |l| format!("limit {l:.1}{unit}"));
                let types: Vec<&str> = p.equipment.keys().map(String::as_str).collect();
                println!(
                    "an hour worth {} lots: {}",
                    p.worth,
                    match () {
                        () if same => "the same".into(),
                        () if types.is_empty() => format!("{limit}, types as given"),
                        () => format!("{limit}, changed {}", types.join(", ")),
                    }
                );
                type Diff = Option<(f64, Option<f64>)>;
                let h = |x: Diff| x.map_or("-".into(), |(m, ci)| format!("{m:+.1}{}", pm(ci, 1)));
                let show = |what: &str, g: &wafertwin_cli::SetGain, value: Diff| {
                    println!(
                        "  {what}: saves {} h (lead time {} h), shipped {:+.1}{}, worth {} lots{}",
                        h(g.cycle_time_h.map(|x| (x, g.cycle_time_ci95))),
                        h(g.lead_time_h.map(|x| (x, g.lead_time_ci95))),
                        g.shipped,
                        pm(g.shipped_ci95, 1),
                        h(value),
                        if k == 0 || same {
                            String::new()
                        } else {
                            format!(
                                "; more than the one before: {} h (lead time {} h), {:+.1}{} lots{}",
                                h(g.more_h.map(|x| (x, g.more_ci95))),
                                h(g.more_lead_h.map(|x| (x, g.more_lead_ci95))),
                                g.more_shipped,
                                pm(g.more_shipped_ci95, 1),
                                level_text(g)
                            )
                        },
                    );
                };
                show("search", &p.gain, p.value);
                if let Some(c) = &p.confirmed {
                    show("later seeds", c, p.confirmed_value);
                }
            }
            if let Some(path) = out {
                let text = serde_json::to_string_pretty(&tuned.equipment).expect("equipment serializes");
                if let Err(e) = std::fs::write(&path, text + "\n") {
                    eprintln!("wafertwin: {}: {e}", path.display());
                    return ExitCode::FAILURE;
                }
                println!("wrote {}", path.display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}
