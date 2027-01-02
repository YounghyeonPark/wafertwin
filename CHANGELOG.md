# Changelog

Release entries for the `wafertwin` distribution are added above by the
release workflow (release-please, from Conventional Commits). The sections
below record schema and project milestones.

## [0.24.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.23.0...v0.24.0) (2026-12-31)


### Features

* **analytics:** fit several logs together and test whether they agree (fit EVENTS...) ([08d1222](https://github.com/YounghyeonPark/wafertwin/commit/08d12228936cb344b1f38b6dc81b42c11f5abd02))
* **analytics:** known repair hours of the failures that damage the tool (fit --major-mttr-of) ([d3df9ed](https://github.com/YounghyeonPark/wafertwin/commit/d3df9ed270d44ccecfe56952581985f27f788933))
* **analytics:** read the failures that damage the tool from a log (fit --equipment-out) ([a29cd5f](https://github.com/YounghyeonPark/wafertwin/commit/a29cd5f76ab8a8061d6b99113be46c77ae00f7f8))
* **analytics:** test whether logs agree on the failures that damage the tool (fit) ([3615caa](https://github.com/YounghyeonPark/wafertwin/commit/3615caab0e08f60ccab0624f150b9d46215454a2))
* **analytics:** whether repairs take longer with the tool's age (fit) ([b6b3b0d](https://github.com/YounghyeonPark/wafertwin/commit/b6b3b0dbada0629968269f24e831ed97793bf90c))
* **cli:** a bound on the PM intervals the searches may set (--max-stretch) ([a211cf3](https://github.com/YounghyeonPark/wafertwin/commit/a211cf35850cb00138216fa95f901d018405abd5))
* **cli:** a budget takes the best set any greedy build kept ([1f411c4](https://github.com/YounghyeonPark/wafertwin/commit/1f411c401450242283f2e3ce870e5b502d06cdfc))
* **cli:** build the budgets' sets at other prices (improve --price-factors) ([135853c](https://github.com/YounghyeonPark/wafertwin/commit/135853c881f0c08d7f5cb39a55fbc5473e2af05f))
* **cli:** check what the refining takes out on more seeds (improve --refine-seeds) ([e8e022b](https://github.com/YounghyeonPark/wafertwin/commit/e8e022bcf417ecebb47496608c2098029c941b16))
* **cli:** failures and stop hours in load-curve; what a PM's grace costs ([e1776a2](https://github.com/YounghyeonPark/wafertwin/commit/e1776a2f6c232dd37e25c622df6d39e2f8f93e24))
* **cli:** improve by fewer failures and less scrap (levers failures:F, scrap:F) ([10a963a](https://github.com/YounghyeonPark/wafertwin/commit/10a963a6d1dd02d66bd88b6c89ec0175b4993379))
* **cli:** improve by lots where clear, by hours where not (improve --objective shipped-first) ([e700bfc](https://github.com/YounghyeonPark/wafertwin/commit/e700bfcad28dee169f1a9be95fdcc3069443b0d4))
* **cli:** lots first, cycle time where they are unclear (--objective shipped-first) ([cc1dba5](https://github.com/YounghyeonPark/wafertwin/commit/cc1dba5494f86cf52682df1206d7c47b89444de8))
* **cli:** more seeds for the steps a greedy build cannot decide (improve --max-seeds) ([2d6f65b](https://github.com/YounghyeonPark/wafertwin/commit/2d6f65b67ccbdb844f2c2b5ac4d87d006505d302))
* **cli:** price hours of lead time (objective worth-lead:W, --worths-lead) ([a7556a9](https://github.com/YounghyeonPark/wafertwin/commit/a7556a979137c26c6704da0756fa5917f21c7abd))
* **cli:** rank the levers again on top of the set (improve --rerank) ([b3699b2](https://github.com/YounghyeonPark/wafertwin/commit/b3699b2f44c91450105baf4b393e4be53b268c4b))
* **cli:** refine the greedy set (improve --refine) ([2ee9a41](https://github.com/YounghyeonPark/wafertwin/commit/2ee9a412572ec746ac5f0d4349d0e62ad6f2e8dd))
* **cli:** search PMs by lots shipped (tune-pm, tune-joint --objective shipped) ([afd0c15](https://github.com/YounghyeonPark/wafertwin/commit/afd0c158594bf32bc37ee47f22661d2ed919fc46))
* **cli:** several factors of a lever are depths of one cut in improve ([f0ba67e](https://github.com/YounghyeonPark/wafertwin/commit/f0ba67e024c44750677f5c882dc4977bb577e623))
* **cli:** show what each budget buys (improve --budgets) ([bf72fa1](https://github.com/YounghyeonPark/wafertwin/commit/bf72fa100d0560ffcecba51f7e477c50ffa513ff))
* **cli:** split PMs into shorter, more frequent ones (lever split:N:H) ([1b882e6](https://github.com/YounghyeonPark/wafertwin/commit/1b882e630f684433c15f5b72cb97043d5874cf83))
* **cli:** the level of two sets with its interval (improve --worths) ([0ad8d06](https://github.com/YounghyeonPark/wafertwin/commit/0ad8d06b63a5a420213f77cdb6dcc7fc370906fc))
* **cli:** the PMs and the release limit for several worths of an hour (tune-joint --worths) ([0d2a7f9](https://github.com/YounghyeonPark/wafertwin/commit/0d2a7f9d1b6c9a6f557d6aef6dfbee48bdbceac1))
* **cli:** the repair time from which PMs pay (wafertwin break-even) ([891d64b](https://github.com/YounghyeonPark/wafertwin/commit/891d64b0f06058c1fe8d6df1fb8e4ceff44fbb22))
* **cli:** the set for several worths of an hour at once (improve --worths) ([1f34961](https://github.com/YounghyeonPark/wafertwin/commit/1f34961b1bb6b81f8e2be1c345400adbef316266))
* **cli:** weigh lots against hours in one figure (objective worth:W) ([332d4cd](https://github.com/YounghyeonPark/wafertwin/commit/332d4cd2133b08671f5a325b6c6ee7fb855a4be8))
* **cli:** whether a PM decision holds within what a log leaves open (break-even, load-curve --case) ([b3402ac](https://github.com/YounghyeonPark/wafertwin/commit/b3402ac165ffe72186571adeaa51f37bc6475694))
* **sim:** a PM may run over to wait for one that covers it (Maintenance.grace) ([2ee53d0](https://github.com/YounghyeonPark/wafertwin/commit/2ee53d0e3d6a59483ec1f339320239b5fcdba7c9))
* **sim:** failures may scrap the lots they hit (EquipmentType.scrap_on_failure) ([507a4c9](https://github.com/YounghyeonPark/wafertwin/commit/507a4c96d1acad52b43d2ba70503c9c3c8dd66cd))
* **sim:** failures that damage the tool (EquipmentType.major_failure) ([e507b96](https://github.com/YounghyeonPark/wafertwin/commit/e507b96049500f516083e5c30a3cfe3f02b2f0f8))
* **sim:** PMs due together in one stop (EquipmentType.pm_merge, lever merge:W:H) ([86ec732](https://github.com/YounghyeonPark/wafertwin/commit/86ec732ead6a66d400b8e16059e32b96dbe13585))
* **sim:** PMs that include the work of others (Maintenance.covers, lever cover) ([19c1525](https://github.com/YounghyeonPark/wafertwin/commit/19c15254a09a34a85538062b26e57035a57f9924))

## [0.23.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.22.1...v0.23.0) (2026-12-25)


### Features

* **analytics:** choose each group's PM reading by AIC ([6217c35](https://github.com/YounghyeonPark/wafertwin/commit/6217c35038f60011772577e8f03920bc835326b5))
* **analytics:** choose the PM reading by BIC (fit --select --criterion bic) ([9dae660](https://github.com/YounghyeonPark/wafertwin/commit/9dae6600983f6520ec7d97dfa39c348cc15cdcd3))
* **analytics:** fit failures at a known PM restoration ([628e61d](https://github.com/YounghyeonPark/wafertwin/commit/628e61df0de8b5f8a99b4c3daab59a03c2267157))
* **analytics:** known restorations per key in the failure fits (fit --restoration-of) ([24ec376](https://github.com/YounghyeonPark/wafertwin/commit/24ec3761531731c7a0147a510d0985e601d37e8c))
* **analytics:** plan PM intervals from failure fits ([5fdfa53](https://github.com/YounghyeonPark/wafertwin/commit/5fdfa537d1e0b9d0866745709613b408b9aa77e5))
* **analytics:** test failure fits for ageing ([087dac3](https://github.com/YounghyeonPark/wafertwin/commit/087dac39804545ec17f714b0fa0df48aacee8cb6))
* **cli:** build a set of levers greedily (improve --greedy) ([502326a](https://github.com/YounghyeonPark/wafertwin/commit/502326a6d795657049ebeaad66a6c10dc6f6b5c8))
* **cli:** compare lines at the same release plans (wafertwin load-curve) ([60d480f](https://github.com/YounghyeonPark/wafertwin/commit/60d480f1fef2bf0bb2f07cbd9970d283a527f934))
* **cli:** confirm the plan keep-up finds on later seeds ([5b07a9b](https://github.com/YounghyeonPark/wafertwin/commit/5b07a9bec3359613fd4088cdd18799f4382e5d0b))
* **cli:** confirm the set improve builds on later seeds ([192888c](https://github.com/YounghyeonPark/wafertwin/commit/192888c43436425a960ee98e90d684353d0fa63d))
* **cli:** costs and a budget for the greedy build (improve --cost, --budget) ([b067f46](https://github.com/YounghyeonPark/wafertwin/commit/b067f46cc0fc4496d3657f8f58d18a370e9b63ed))
* **cli:** fit failure models and plan PMs from an event file ([2e7b526](https://github.com/YounghyeonPark/wafertwin/commit/2e7b5263aa0f84f900ceb7296b1fd0beb57fba4c))
* **cli:** give keep-up intervals, adaptive seeds and a half-horizon window ([61e7e83](https://github.com/YounghyeonPark/wafertwin/commit/61e7e8324112ff44a0c4a942d1ec2f86105b2b62))
* **cli:** measure improvements on top of a chosen set (improve --base) ([8b012b7](https://github.com/YounghyeonPark/wafertwin/commit/8b012b7dc13d76e2d80b1f63ea8079f63aa81e6c))
* **cli:** plan a key's PM at a restoration of its own (fit --plan-restoration-of) ([0d996de](https://github.com/YounghyeonPark/wafertwin/commit/0d996deec9878e425478eac111e6fa5a4d5c6a8b))
* **cli:** plan PMs counted in wafers ([883e546](https://github.com/YounghyeonPark/wafertwin/commit/883e5461574198678a392b1ac3e2a3cb82c6f18d))
* **cli:** price each cause of downtime by simulation ([d030ba9](https://github.com/YounghyeonPark/wafertwin/commit/d030ba981d168ab689b92fd594f1f0e318439b11))
* **cli:** price setup times in downtime ([e34892b](https://github.com/YounghyeonPark/wafertwin/commit/e34892b39b6ee37fde6596d02ebd0e8c45527fd0))
* **cli:** search setup campaigns with tune-pm --campaigns ([3a2f597](https://github.com/YounghyeonPark/wafertwin/commit/3a2f597bad1f378d977b189594c477ec39429eaa))
* **cli:** search the release limit again with the improved line (improve --tune) ([c4e8a03](https://github.com/YounghyeonPark/wafertwin/commit/c4e8a03e51cc48e062ea0718a1648d9a08b556b9))
* **cli:** search the release plan a line keeps up with (wafertwin keep-up) ([b2a630e](https://github.com/YounghyeonPark/wafertwin/commit/b2a630e796ceb11358a0b973a342f910ab178c1c))
* **cli:** start the PM search from fitted plans ([d06547c](https://github.com/YounghyeonPark/wafertwin/commit/d06547c095e393569ee4cbf5cabb9a60e7f99782))
* **cli:** start tune-joint's PM search from fitted plans ([7ce77a4](https://github.com/YounghyeonPark/wafertwin/commit/7ce77a482e8c6bb0ae62dee9ee8f7295559e500a))
* **cli:** weigh a tool more against shorter setups (improve) ([c7e05c7](https://github.com/YounghyeonPark/wafertwin/commit/c7e05c7c55afc904ef78f29140aa8cd66f6c4162))
* **cli:** weigh improvements by lots shipped (improve --objective shipped) ([b9a301c](https://github.com/YounghyeonPark/wafertwin/commit/b9a301cf7d27b0865c80ffd2afcf164c1006c509))
* **cli:** weigh levers together against their parts (improve --combo) ([e28be5c](https://github.com/YounghyeonPark/wafertwin/commit/e28be5c9dec4857c619190eeaccf5a48e6eb9045))
* **cli:** weigh shorter PMs and repairs in improve ([6fce642](https://github.com/YounghyeonPark/wafertwin/commit/6fce64252c01e55ac81a3cd11a1419f6db6af497))
* **sim:** dispatcher lsm, least setup and most lots ([094ae33](https://github.com/YounghyeonPark/wafertwin/commit/094ae339a00a97ee7106fcf93030b292161e3f0b))
* **sim:** stagger PM phases over a group's tools ([de7f7a7](https://github.com/YounghyeonPark/wafertwin/commit/de7f7a7a88fab380c71a26b93c5f520d42578cad))


### Bug Fixes

* satisfy clippy 1.101 (then_some for cheap values) ([91d1019](https://github.com/YounghyeonPark/wafertwin/commit/91d10199fadefcf4639ea45d2db30727d0f52f16))

## [0.22.1](https://github.com/YounghyeonPark/wafertwin/compare/v0.22.0...v0.22.1) (2026-12-19)


### Bug Fixes

* **analytics:** read a failure shown at a PM's end as due in the PM ([08d0a9b](https://github.com/YounghyeonPark/wafertwin/commit/08d0a9baf0be94b0908290e082ca9d8765784d3d))

## [0.22.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.21.0...v0.22.0) (2026-12-19)


### Features

* **analytics:** let the failure clock run through PMs (pm_clock) ([c242331](https://github.com/YounghyeonPark/wafertwin/commit/c2423311004239da9e04fa741a575baeb79c1f88))

## [0.21.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.20.0...v0.21.0) (2026-12-18)


### Features

* **cli:** compare tune-joint trials with the baseline seed by seed ([b44b932](https://github.com/YounghyeonPark/wafertwin/commit/b44b9324d7944582684c405211b30d00e2630e42))

## [0.20.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.19.0...v0.20.0) (2026-12-18)


### Features

* **cli:** search PMs and the release limit in turn (tune-joint) ([45fb919](https://github.com/YounghyeonPark/wafertwin/commit/45fb919c9d625300585d05528e6136b9d8940866))

## [0.19.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.18.0...v0.19.0) (2026-12-18)


### Features

* **cli:** add seeds while a tuning comparison is unclear (--max-seeds) ([0cbd564](https://github.com/YounghyeonPark/wafertwin/commit/0cbd564c1a42eb5fd9413ffa9ddaeecf00e0a8df))

## [0.18.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.17.0...v0.18.0) (2026-12-17)


### Features

* **cli:** search PM intervals by simulation (tune-pm) ([c3dd1f7](https://github.com/YounghyeonPark/wafertwin/commit/c3dd1f75c3e50a6ede7b0e65637bfba726c512df))

## [0.17.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.16.0...v0.17.0) (2026-12-17)


### Features

* **sensors:** link a drift to a sensor and calibrate APC from it (schema 0.51.0) ([26d63e9](https://github.com/YounghyeonPark/wafertwin/commit/26d63e97cbb74681b6650ea3561cd088da4ff8d5))
* **sim:** run-to-run control as a lag that levels the drift off (schema 0.52.0) ([12ba067](https://github.com/YounghyeonPark/wafertwin/commit/12ba0678c85378fd733274522ae3fe248480a22f))

## [0.16.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.15.0...v0.16.0) (2026-12-17)


### Features

* **analytics:** fit failure models and PM restoration from events ([f9009d5](https://github.com/YounghyeonPark/wafertwin/commit/f9009d5d38037ebed184362ce2a464ed71776802))


### Bug Fixes

* **sim:** restart the failure clock before a following PM starts ([b68b03a](https://github.com/YounghyeonPark/wafertwin/commit/b68b03a7353993d282bcbe55c49e486ad2267eda))

## [0.15.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.14.0...v0.15.0) (2026-12-16)


### Features

* **sim:** imperfect maintenance by virtual age (schema 0.50.0) ([65c7d36](https://github.com/YounghyeonPark/wafertwin/commit/65c7d3689148037f27e4d79c4d308f9dd0a8d3fd))

## [0.14.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.13.0...v0.14.0) (2026-12-16)


### Features

* **sim:** PMs that leave the tool as good as new (schema 0.49.0) ([61bc5e9](https://github.com/YounghyeonPark/wafertwin/commit/61bc5e99c02d452cbfbb8f23c11821ce7c618b66))

## [0.13.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.12.0...v0.13.0) (2026-12-16)


### Features

* **sim:** PM plans due on process drift (schema 0.48.0) ([bf215a9](https://github.com/YounghyeonPark/wafertwin/commit/bf215a9fa1a79dbc3d8d79d904d1aa12f6edd7c2))
* **sim:** process drift and run-to-run control (schema 0.47.0, ADR 0009) ([d5567e0](https://github.com/YounghyeonPark/wafertwin/commit/d5567e054abb4087c2493440bb877c3892311f05))

## [0.12.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.11.1...v0.12.0) (2026-12-15)


### Features

* **sim:** look-ahead batching over several steps (schema 0.45.0) ([55da238](https://github.com/YounghyeonPark/wafertwin/commit/55da2380c10a835f4d743d1c74c1c59d66e0ef59))
* **sim:** weigh the lots' waiting in look-ahead batching (schema 0.46.0) ([39618bb](https://github.com/YounghyeonPark/wafertwin/commit/39618bbccfb79a482b634a2aebc8c7cb46808c0b))

## [0.11.1](https://github.com/YounghyeonPark/wafertwin/compare/v0.11.0...v0.11.1) (2026-12-15)


### Bug Fixes

* **amhs:** passing lanes at bay ports and stockers too ([7b4253f](https://github.com/YounghyeonPark/wafertwin/commit/7b4253fc14079d62b30e8448f660cbbc55e3adbb))

## [0.11.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.10.0...v0.11.0) (2026-12-15)


### Features

* **amhs:** lanes per rail edge and passing lanes at the ports (schema 0.44.0) ([542c9ee](https://github.com/YounghyeonPark/wafertwin/commit/542c9eee2cf9637a2f3166afd7e7598a655cd1da))
* **sim:** rail lanes let vehicles overtake a loading one (schema 0.43.0) ([eec732f](https://github.com/YounghyeonPark/wafertwin/commit/eec732f1e64ccbd47c7c611b8c1b18df28ce71eb))

## [0.10.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.9.0...v0.10.0) (2026-12-15)


### Features

* **sim:** two-way rails as one track (schema 0.42.0) ([6fe203c](https://github.com/YounghyeonPark/wafertwin/commit/6fe203cba603918db8b3e2635ad474b94337c614))
* **viewer:** bay vehicles on the intrabay rails ([2c76a5e](https://github.com/YounghyeonPark/wafertwin/commit/2c76a5e77412eb6b76b10d8e991692228769e6de))

## [0.9.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.8.0...v0.9.0) (2026-12-15)


### Features

* **sensors:** a baseline for the APC correction alarm (schema 0.40.0) ([41717c7](https://github.com/YounghyeonPark/wafertwin/commit/41717c77906f4ba826f51fb56fe0608cb0cd9971))
* **sim:** intrabay vehicles block each other on the rail (schema 0.41.0) ([57f0175](https://github.com/YounghyeonPark/wafertwin/commit/57f0175050011a6d3abd6d62d42ef27bbf8adbaf))

## [0.8.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.7.0...v0.8.0) (2026-12-15)


### Features

* **sensors:** alarms from the APC correction (schema 0.38.0) ([227eacf](https://github.com/YounghyeonPark/wafertwin/commit/227eacfe1eda7af7f813c79ca81c3cea625b5b51))
* **sim:** vehicles of each bay's own on its intrabay rail (schema 0.39.0) ([c92cc7c](https://github.com/YounghyeonPark/wafertwin/commit/c92cc7c9c7ce928a71f6a3b4607b50a15aef7d1e))

## [0.7.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.6.0...v0.7.0) (2026-12-15)


### Features

* **amhs:** vehicle acceleration and deceleration (schema 0.36.0) ([2264af5](https://github.com/YounghyeonPark/wafertwin/commit/2264af55a41f446d9ecf76ce737cbef7fdb55494))
* **sim:** pre-dispatch, a lot bound to a tool at its move's start (schema 0.37.0) ([912bc7f](https://github.com/YounghyeonPark/wafertwin/commit/912bc7ff4e4fa005df91dc0efa70b28efc606871))

## [0.6.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.5.0...v0.6.0) (2026-12-14)


### Features

* **sensors:** common-cause faults across the sensors of a tool (schema 0.33.0) ([1cc9a70](https://github.com/YounghyeonPark/wafertwin/commit/1cc9a705886eb52a0ec0f6f07c5eb7d0eb34c251))
* **sensors:** run-to-run control (APC) of the measured process (schema 0.35.0) ([457642f](https://github.com/YounghyeonPark/wafertwin/commit/457642f41a05da93bdf27c3a09f20c4fd2370ad9))
* **sim:** send lots to the bay of a free tool of a group in several bays (schema 0.34.0) ([9ced7be](https://github.com/YounghyeonPark/wafertwin/commit/9ced7be04a65045d58903dbb475a88067b45a7fd))

## [0.5.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.4.0...v0.5.0) (2026-12-14)


### Features

* **sensors:** noise bursts, dropouts and a KPI for false-alarm maintenances (schema 0.32.0) ([b1f1ed9](https://github.com/YounghyeonPark/wafertwin/commit/b1f1ed9cfdd5684d346333176845141d361d2a09))
* **sim:** maintenance policies see the next PM and the group, maintain in a PM or ask again later ([bbc029e](https://github.com/YounghyeonPark/wafertwin/commit/bbc029e69bb56bd359f82b624391edca32437c06))

## [0.4.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.3.0...v0.4.0) (2026-12-14)


### Features

* **py:** tune the release-control limit from Python ([ab9bfa2](https://github.com/YounghyeonPark/wafertwin/commit/ab9bfa269cfc625b41d52c675a779c1e3ed191b3))
* **sim:** lots for a tool in another bay ride a vehicle there (schema 0.31.0) ([0307974](https://github.com/YounghyeonPark/wafertwin/commit/0307974aa44d7b7d846774fc99662b05a5a5e835))

## [0.3.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.2.0...v0.3.0) (2026-12-14)


### Features

* **cli:** wafertwin tune --seeds runs every limit on several seeds ([4b15406](https://github.com/YounghyeonPark/wafertwin/commit/4b15406d6c4cb05712470d2cd802c41588b7350e))
* **sim:** random transport times around a fixed time (schema 0.30.0) ([4b15406](https://github.com/YounghyeonPark/wafertwin/commit/4b15406d6c4cb05712470d2cd802c41588b7350e))

## [0.2.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.1.0...v0.2.0) (2026-12-13)


### ⚠ BREAKING CHANGES

* **core:** Rust callers can no longer build these types with struct expressions outside their crate; a match on EventKind needs a _ arm.

### Features

* **cli:** wafertwin tune searches the release-control limit ([6ddc794](https://github.com/YounghyeonPark/wafertwin/commit/6ddc794e871f616687e6c8dc688d1e92cab9dc2e))
* **core:** non-exhaustive public Rust types (ADR 0008) ([ff5f633](https://github.com/YounghyeonPark/wafertwin/commit/ff5f63335d6bcce23a4fcaecea484610ddf083c4))
* **sim:** super hot lots reserve their next tool from track-in (schema 0.29.0) ([6ddc794](https://github.com/YounghyeonPark/wafertwin/commit/6ddc794e871f616687e6c8dc688d1e92cab9dc2e))


### Bug Fixes

* **ingest:** read SMT2020 LTL dedications given at the earlier step ([2d7275a](https://github.com/YounghyeonPark/wafertwin/commit/2d7275a00f2bc07e90299cbed21d15b6433251f1))

## [0.1.0](https://github.com/YounghyeonPark/wafertwin/compare/v0.1.0...v0.1.0) (2026-12-13)


### ⚠ BREAKING CHANGES

* rename to wafertwin and ship one distribution
* the engine is required; Python dispatcher plugins are not run by the simulator yet.

### Features

* **amhs:** intrabay rails with tool load ports, networks from drawn rails ([3807d72](https://github.com/YounghyeonPark/wafertwin/commit/3807d72cc2d724be3b3f1171414475b6eb0037cd))
* **amhs:** line stocker where lots start and ship ([793e9fc](https://github.com/YounghyeonPark/wafertwin/commit/793e9fcaaf2eee5d22ec0246e5ddf404d63447c9))
* **amhs:** speed limits on rail segments ([2bb2682](https://github.com/YounghyeonPark/wafertwin/commit/2bb26825a6ee3186d93edce524ea16f19db34a09))
* **analytics:** delivery KPIs from due dates ([ec1b4e4](https://github.com/YounghyeonPark/wafertwin/commit/ec1b4e4b3e49b5a8743ce92b075bfa97f3c13af3))
* **capacity:** report steps whose planned time is off their timed recipe ([8d3391d](https://github.com/YounghyeonPark/wafertwin/commit/8d3391d743482cef01b84411d847f211e178e6e4))
* **ingest:** import SMT2020 testbed workbooks ([ccc7f98](https://github.com/YounghyeonPark/wafertwin/commit/ccc7f983769b9da81b7f043655135af5bc6808ba))
* **ingest:** read and write floor plans as IFC models ([9a9c625](https://github.com/YounghyeonPark/wafertwin/commit/9a9c625b769f5ce097bf4f65605b951425b4b2f5))
* **ingest:** read and write the AMHS in IFC models ([22c5f09](https://github.com/YounghyeonPark/wafertwin/commit/22c5f0911d718a2ccd04350b7be7c8b788d42d6d))
* **ingest:** read floor plans from DXF drawings ([145090a](https://github.com/YounghyeonPark/wafertwin/commit/145090ae99a69721eb5d91ffc3b6607e09851c45))
* **ingest:** read scanned line drawings with OCR tool tags ([38cd234](https://github.com/YounghyeonPark/wafertwin/commit/38cd2341b32cca94c12ac77dabfe496927bd9d3a))
* **ingest:** read SMAT2022 floors and OHT networks (--smat) ([84f2cc3](https://github.com/YounghyeonPark/wafertwin/commit/84f2cc38aebe068d38ce0938979e7e5b99286cd5))
* **ingest:** read tools, bays and the cleanroom from floor-plan images ([ad6d42b](https://github.com/YounghyeonPark/wafertwin/commit/ad6d42b5fe8ba4d3d6bfc8484a30a84504c13790))
* **ingest:** release SMT2020 engineering lots from their sheet ([07ce9dd](https://github.com/YounghyeonPark/wafertwin/commit/07ce9ddf3ad3fb6028b400c8625eb3825ac0810c))
* **ingest:** synthetic fab generator for large-fab studies ([954586c](https://github.com/YounghyeonPark/wafertwin/commit/954586cee82998e0f99600ecd258c588695efd58))
* initial import of fabtwin ([b5976e6](https://github.com/YounghyeonPark/wafertwin/commit/b5976e6231cd5e6bca938dd48ce35b47f6060b9d))
* **layout:** bay-rows solver orders bays in rows by lot flow ([851c646](https://github.com/YounghyeonPark/wafertwin/commit/851c6462c6c24a50ae46256657a7f85728d520f1))
* **layout:** bay-spine solver with rows facing an AMHS aisle ([63a981a](https://github.com/YounghyeonPark/wafertwin/commit/63a981a9310a7e6b458867e99061358cbb57dcfa))
* **layout:** simulated annealing and a row-count setting for bay-rows/bay-spine ([aa86f2b](https://github.com/YounghyeonPark/wafertwin/commit/aa86f2b038f85bf596e4cdc072d68e919a0046e9))
* Parquet output and an engine-held EventLog for large fabs ([7ec6a2c](https://github.com/YounghyeonPark/wafertwin/commit/7ec6a2c2769d9ae5857b7431947b0c1dfc4ce13f))
* remove the Python reference implementations (ADR 0005, stage 8c) ([787a06f](https://github.com/YounghyeonPark/wafertwin/commit/787a06fee153bd0cef990ffd010411a9487d88e5))
* **sensors:** ageing, sensor faults, false alarms and alarm stats (schema 0.15.0) ([c979ae6](https://github.com/YounghyeonPark/wafertwin/commit/c979ae67e12488739472fa45e8bd9923d5b6b26f))
* **sim:** AMHS vehicle contention (schema 0.16.0) ([4c502e0](https://github.com/YounghyeonPark/wafertwin/commit/4c502e0d3736386516103d0b3f03ca4fc62f9f1e))
* **sim:** bay buffers send lots to the nearest stocker (schema 0.20.0) ([cbf0750](https://github.com/YounghyeonPark/wafertwin/commit/cbf075072c15ae0565bab2be12b617e7bfaad755))
* **sim:** condition-based maintenance policies (schema 0.14.0, ADR 0007) ([30f63e1](https://github.com/YounghyeonPark/wafertwin/commit/30f63e1ee595dad39ec50aa2c773b3ddd83eadb0))
* **sim:** CONWIP release control (schema 0.24.0) ([89f092b](https://github.com/YounghyeonPark/wafertwin/commit/89f092b8bf24e56691fc68af18d505cb680aaaaa))
* **sim:** cqt dispatcher, critical queue time deadlines first ([a4207ff](https://github.com/YounghyeonPark/wafertwin/commit/a4207ffb8ede6fe44a4048f2d197b4c974d7d7ae))
* **sim:** critical queue time start control (max_lots) ([ddc1dbc](https://github.com/YounghyeonPark/wafertwin/commit/ddc1dbc13bbf5c7570a0b3770fb27353dcab810c))
* **sim:** held lots take up their tool's port (BayBuffer.port_lots) ([d530232](https://github.com/YounghyeonPark/wafertwin/commit/d530232a178a8512d443c87f815e7f6cdc55dd5d))
* **sim:** hold lots for a full bay at their origin (schema 0.26.0) ([6296f37](https://github.com/YounghyeonPark/wafertwin/commit/6296f37131ea608157f66eafb53c0596e1324396))
* **sim:** look-ahead batching (schema 0.23.0) ([3f3c6d1](https://github.com/YounghyeonPark/wafertwin/commit/3f3c6d14fee70ce0c4cc09a8c05b9c3379aff5bb))
* **sim:** lot priorities and super hot lots (schema 0.6.0) ([703b2fd](https://github.com/YounghyeonPark/wafertwin/commit/703b2fddee5c90dc28972e4f943c57ab322da56c))
* **sim:** lots leave from the bay of the tool that ran them ([59588a5](https://github.com/YounghyeonPark/wafertwin/commit/59588a5c0540cca23a6c4f616925f4e8f80a9e56))
* **sim:** LTL dedication (Step.dedicated_to) ([e26cea6](https://github.com/YounghyeonPark/wafertwin/commit/e26cea664e3b2cc34ade3e86ae7713644661c594))
* **sim:** ports on the main line: loading vehicles block the rail ([782f724](https://github.com/YounghyeonPark/wafertwin/commit/782f72405598009678078e86b2961e8bde61da8d))
* **sim:** preventive maintenance and per-lot sampling (schema 0.5.0) ([d147c2a](https://github.com/YounghyeonPark/wafertwin/commit/d147c2afe9b1ffba2452737b320dfd9c781075d9))
* **sim:** rail blocking: vehicles drive edge by edge and wait for the ones ahead ([cf13962](https://github.com/YounghyeonPark/wafertwin/commit/cf13962a332152868506c85ef22343ae511b4426))
* **sim:** random process times, PM durations and release intervals (schema 0.9.0) ([dc1c90b](https://github.com/YounghyeonPark/wafertwin/commit/dc1c90b03c06b45ddd1b4ad1d0f8851297c734b3))
* **sim:** rework and critical queue times (schema 0.8.0) ([9741be1](https://github.com/YounghyeonPark/wafertwin/commit/9741be1be60f9d5d8c6c003736d05e3b5bd67798))
* **sim:** run Python dispatchers in the engine ([b14cd75](https://github.com/YounghyeonPark/wafertwin/commit/b14cd7529d5ec5ea86ab6e3e5ba51e9ca983bb04))
* **sim:** run Python maintenance policies in the engine ([dbdeba8](https://github.com/YounghyeonPark/wafertwin/commit/dbdeba81545db94ff67397dae38a0b66c50852a0))
* **sim:** setup campaigns (SetupChange.min_runs) ([34451f4](https://github.com/YounghyeonPark/wafertwin/commit/34451f475d7a00813ed192f6e3aa4ffe2c83497a))
* **sim:** setups with setup states, a setup matrix and the ls dispatcher (schema 0.7.0) ([2cf0f47](https://github.com/YounghyeonPark/wafertwin/commit/2cf0f4739603483573b6d183dff3450083a37031))
* **sim:** SPT, EDD and critical-ratio dispatchers with due dates ([8a9ca9f](https://github.com/YounghyeonPark/wafertwin/commit/8a9ca9fe94355237e9011e8b586cbe8e62073000))
* **sim:** stocker capacity and crane handling for bay buffers (schema 0.21.0) ([8ab57a0](https://github.com/YounghyeonPark/wafertwin/commit/8ab57a095955994d8872ed87684f675a2fb8192c))
* **sim:** stocker cranes and load-aware stocker choice (schema 0.22.0) ([a3352e0](https://github.com/YounghyeonPark/wafertwin/commit/a3352e02fde5f7f2292dbe52c8dbdb2d3aa82203))
* **sim:** timed recipes set process times (Recipe.time_min, wafer_time_min) ([d10d03f](https://github.com/YounghyeonPark/wafertwin/commit/d10d03fef6edec260c6dc367acfdb5dc0164dfe1))
* **sim:** winq dispatcher (work in next queue) and CLI --dispatch ([f109eb3](https://github.com/YounghyeonPark/wafertwin/commit/f109eb3a9a9349ce75edb7899fe09577e6341b4f))
* **sim:** workload release on the bottleneck (schema 0.25.0) ([1370b67](https://github.com/YounghyeonPark/wafertwin/commit/1370b67c8b615af7f435877d018aaafda04c07c0))
* **viewer:** draw AMHS vehicles in the 3D viewer ([e632e6c](https://github.com/YounghyeonPark/wafertwin/commit/e632e6ca74e49ffe246cd9b5c4de8535cf718f26))


### Bug Fixes

* **core:** leave Bay.faces out of Python output when south ([7e575fc](https://github.com/YounghyeonPark/wafertwin/commit/7e575fce55c7fa7ca27c297c5de14f007190ae2f))
* **numeric:** platform-identical libm instead of the C library ([15f231e](https://github.com/YounghyeonPark/wafertwin/commit/15f231ee5d7b6a6ff9a252aaa012cc7a8cea9809))


### Performance Improvements

* **cli:** stream events through a temporary Parquet file ([95815fa](https://github.com/YounghyeonPark/wafertwin/commit/95815faabc91b88c56320bdd460ffa1eff8a6dc9))
* **cli:** write sensor alarms apart to skip the second streamed pass ([5644184](https://github.com/YounghyeonPark/wafertwin/commit/5644184d819920f59600b6e9c1d00f622fccb15e))
* **core:** share event texts to halve the memory of large runs ([ab2ae18](https://github.com/YounghyeonPark/wafertwin/commit/ab2ae183a28c2251a094af6f676166c663b88fbc))
* **parquet:** read events by column chunks ([376e428](https://github.com/YounghyeonPark/wafertwin/commit/376e4285379c86f50f4a4c563df4f771394be0f2))
* **sensors:** build the sensor index one event at a time ([b848d38](https://github.com/YounghyeonPark/wafertwin/commit/b848d38f87253512c9b1f4ec335b5e40aedddc7a))


### Code Refactoring

* rename to wafertwin and ship one distribution ([3fd8517](https://github.com/YounghyeonPark/wafertwin/commit/3fd851760b6dd684c649fa661fcd17d820f5c404))

## Unreleased

- ingest: `corrections.apply_corrections` makes a plan read from an image again with
  the corrections of a JSON file (tools confirmed, removed, added, retyped; bays;
  the cleanroom); the picture of `draw_findings` has the ids and a pixel grid for it
- ingest: `overlay.draw_findings` draws what `read_floorplan` or `read_scan` found
  over the image, coloured by whether it needs a check, with the numbered issues;
  `FloorPlan.marks` has the same as data (`Mark`: kind, box, id, issues)
- ingest: `read_scan(method="names")` reads real plotted plans: tools in thin,
  broken lines, named by text without numbers; `method="auto"` turns to it when
  most tools have no tag
- ingest: `read_scan` finds tools with rounded, cut, missing or stepped corners
  among hatching and dimension lines; `Clutter.outline` draws them
- ingest: `read_scan` gets bays and tools right when dimension lines and axes are
  drawn as heavily as the walls, and lists bays whose size is in doubt;
  `Clutter.line_px` draws them so
- ingest: `check_plan` compares the tools read from a drawing with the fab spec
  (numbering, tool counts, types the routes need, a list of tool ids);
  `read_scan` reports types whose numbers do not run through, which shows a tag
  misread with high confidence
- ingest: `read_scan` reads line drawings with hatching, dimension lines, axes,
  columns, doors and a sheet frame (`method="auto" | "outlines" | "lines"`), and
  tags of types such as `CMP-1`; tags read with doubt are listed in `issues`.
  `render_scan(clutter=Clutter(...))` draws such drawings
- docs: the README is short now; its feature descriptions and studies moved,
  unchanged, to the guide on the docs site (`docs/guide/`), where each page opens
  with when to use it, a command and its main findings
- Schema 0.60.0: `Scenario.pm_window_h` (`--pm-window H`, py `pm_window_h=`):
  PMs by hours or wafers start only at stops of the whole line every H hours,
  each at the stop nearest to when it falls due. Weekly stops against each
  group at its own times: -4.8 h of cycle time on the generated study fab,
  -149 h on HVLM with the same PMs; `--pm-stagger` is better on both
- `fit --plan-group seen|together|staggered` (Rust `FitRun::plan_group`,
  `PmPlanOptions::group` with `PmGroup`; Python `analytics.plan_pm(group=PmGroup(..))`):
  PM intervals for the shortest wait of a tool group's work instead of one
  tool's availability, from its tools, load, job hours and how unevenly the
  jobs come (new in `down_times`: `logs`, `load`, `job_h`, `variation`), with
  the PMs together or staggered; `PmPlan` gets `group`, `wait_h`,
  `wait_h_without` and `wait_curve`. `tune-pm` and `tune-joint --from-plan
  --plan-group` start from such plans. On the generated study fab: -4.3 h of
  cycle time staggered against -3.4 h with plans for one tool. Plans without
  it are unchanged
- docs: a group's PMs at once cost less than said when all groups stop at the
  same hour (the README's table on `--with-plans` compared the two)
- The searches and comparisons (`tune`, `tune-pm`, `tune-joint`, `improve`,
  `downtime`, `break-even`, `keep-up`, `load-curve`) warn before they start when a
  group's tools do their PMs at the same time (Rust `line_pm_overlaps`, py
  `_engine.line_pm_overlaps`), on the line with the levers of `--base` pulled
  (py `base=`); `load-curve` also of each `--line` and `--case` whose PMs come
  together otherwise than in the line it is compared with (Rust
  `curve_pm_overlaps`). HVLM: the best lever of `improve` with the PMs
  together saves nothing once they are staggered (README).
- `wafertwin fit --service-draft DRAFT.json` (Rust `service_draft`,
  `SilentTool::to_h`; py `SilentTool.to_h`) writes the tools that fell silent as
  taken out at their last event, to look through and give to `--service`. Given
  back as it is, it fits as the true times do (README). A service file given per
  log may now name a tool that only the log it carries on shows.
- `wafertwin run` and `fit` warn when a group's tools do their PMs at the same
  time (Rust `pm_overlaps`, `Summary::pm_overlaps`, `Fitted::pm_overlaps`, py
  `analytics.pm_overlaps`), and `fit --with-plans` reminds of `--pm-stagger`:
  the plans are for one tool at a time. HVLM: 58 groups named, none staggered.
- Schema 0.59.0: tools with a model of their own (`EquipmentType.tools`,
  `ToolModel`): failures, repairs and PM plans of single tools that differ from
  their type's, run by the simulator. `wafertwin fit --set-apart --equipment-out`
  writes them for the tools it sets apart (py `apply_fit(apart=)`),
  `--with-plans` puts in the planned PM intervals. Lever `alike` of `improve`
  and `load-curve`: what mending such tools is worth. On a generated fab the
  plans save 3.7 h of 86 with staggered PMs and cost 1.1 h without (README).
- `wafertwin fit --set-apart` (Rust `FitOptions::set_apart`,
  `SelectOptions::set_apart`, `FitRun::set_apart`, `FailureFit::apart`,
  `down_times_of`; py `set_apart=`, `down_times(fits=)`): the tools that fail more
  often than the others of their key get a fit and a PM plan of their own, and
  the others one without them. Two of 10 tools with a third of the life: down 2.25 %
  instead of 2.60 % (README).
- `wafertwin fit` tests whether the tools of a key fail alike, gives the shape of
  a single tool where they do not, and names the tools that fail more often than
  the others (Rust `FailureFit::tool_spread`, `ToolSpread`, `ToolShare`,
  `frequent_failers`, `Fitted::often`; py `tool_spread`, `frequent_failers`).
  One bad tool of 10 (a third of the life): shape 3 fits as 2.0, that of a single
  tool as 2.9 (README). What PMs restore is fitted along with it.
- `wafertwin fit --service SERVICE.json` (Rust `Service`,
  `FailureLog::serving`; py `service=` on `fit_failures`,
  `select_failure_models` and `down_times`): when tools came into the line and
  were taken out; they count only in between. `fit` names tools that fell
  silent before the log ends (`Fitted::silent`, Rust and py `silent_tools`).
  Three of 10 tools taken out and not told, shape 3 fits as 1.1-1.5 (README).
- `wafertwin fit` warns when tools taken as new look in use before the log
  begins (Rust `FailureFit::start_p`, `combined_start_p`, `Fitted::start_p`; py
  `FailureFit.start_p`, `combined_start_p`). HVLM: none of 16 logs of new tools,
  all 16 of tools in use (README).
- Fixed: the first repair of a tool that a log shows down from its start was
  ignored, and the tool aged through it. It is new after that repair.
- `wafertwin fit --start-ages AGES.json` and `--in-use` (Rust
  `FailureLog::aged`, `FailureLog::in_use`, `FailureLog::has`; py `start_ages=`,
  `in_use=` on `fit_failures` and `select_failure_models`): the ages of tools that
  were in use before the log begins, or leave out what they did until they were
  first as good as new. `FailureFit::failures_left_out` counts the failures
  without an age. Taken as new, tools of shape 3 that fail every five months
  fit as shape 2 from a year's log (README).
- `wafertwin fit EVENTS --then EVENTS`: a log that carries on another, as the
  next year of the same fab (Rust `FailureLog::then`, `FailureLog::parts`,
  `AnalyticsError::LogOrder`; py `carry_on=` on `fit_failures`,
  `select_failure_models` and `down_times`): its tools keep their age, and repairs
  and PMs under way go on. The pieces of a cut log give the fit of the whole
  one; fitted apart, tools that fail every few months lose a third of
  their shape (README).
- Fixed: a failure as a tool's first event counted as one at age 0 and drove
  the fitted shape to 0.05. It is left out: the tool's age is not known.
- `wafertwin fit EVENTS...`: several logs (years, or fabs with the same types)
  fitted together, one model per key, with a test whether they agree (Rust
  `FailureLog`, `fit_failures_in`, `select_failure_models_in`,
  `down_times_in`, `FailureFit::agreement`; CLI crate `fit_logs`,
  `read_failure_log`, `Fitted::logs`; py `more_logs=`, `FailureFit.agreement`).
  `LogAgreement::majors_p` tests the failures that damage the tool, their
  probability and start age, on their own.
  `--key-of` once or per log. The command reads a log event by event instead of
  holding it in memory. HVLM: eight years with the repair hours given settle
  the PM decision that no single one does (README).
- `wafertwin fit --major-mttr-of KEY=H` (Rust `FitOptions.major_mttr_h`,
  `SelectOptions.major_mttr_h`; py `major_mttr_h=` on `fit_failures` and
  `select_failure_models`): the known mean hours of a repair after a failure
  that damages the tool; the log then gives only how often they come (with an
  upper bound when it holds none) and from what age. HVLM: a third less
  between the ends of the range, still no decision from one log (README).
- `break-even` and `load-curve --case NAME=EQUIPMENT.json` (py `cases=`): the
  same comparison with other equipment, and whether the answer holds in every
  case. `wafertwin fit --equipment-range` (Rust `apply_fit_at`, `Bound`; py
  `apply_fit(bound=)`) writes the cases a log leaves open: major failures at
  both ends of the interval of their cost. HVLM: the PM decision holds for
  none of 24 logs, two of which misled when read by their fitted values
  (README). `wafertwin_cli::fitted_equipment` takes a `Bound`.
- `FailureFit.repairs` (`RepairFit`, `MajorFit`; Rust, py, `wafertwin fit`):
  the repair times' distribution and the failures that damage the tool among
  them: probability, repair hours, the age they start at. `apply_fit` (Rust,
  py) and `wafertwin fit --spec SPEC --equipment-out EQ.json` turn a fit into
  the simulator's equipment types. HVLM logs of 360 days: damage found in 32
  of 32 fits, its start age in 16 of 16; its cost stays uncertain (README).
- `tune-pm` and `tune-joint --max-stretch X` (Rust `PmTuning.max_stretch`; py
  `max_stretch=`): no PM interval longer than X times the spec's, over all
  rounds; longer factors and 0 are tried at X. HVLM's planar PMs: x 1.25
  gives 62 % of the lots of dropping them, at about a third of the mean loss
  if wear does damage (README).
- `FailureFit.repair_age` (`RepairAge`; Rust, py, `wafertwin fit`): whether
  repairs take longer the older the tool failed, as damage by wear does:
  mean repair hours of the younger and older half of the failures and a
  permutation p-value. HVLM: finds damage past 120 h in 14 of 16 cases,
  damage at random in 1 of 16 (README).
- Schema 0.58.0: `EquipmentType.major_failure` (`MajorFailure`
  `probability`, `mttr_h`, `from_age_h`): failures that damage the tool take a
  much longer repair, with `from_age_h` only on a tool that has run so long
  since it was renewed. The `failure` event then has the hours as `value`;
  `GroupKpi.major_failures`, `RateRun.major_failures`,
  `wafertwin_equipment::mean_ttr_h`, `EquipmentType::scale_repairs`. HVLM:
  the rarer planar PMs hold against damage at random, not against damage
  that comes with wear (README).
- `wafertwin break-even` (Rust `break_even`, `BreakEvenOptions`,
  `BreakEven`, `BreakEvenAt`; py `_engine.break_even`): the mean repair time
  from which an equipment type's PMs pay, against none or rarer ones, by
  simulation, with the repair times at which the seeds settle it. HVLM's two
  planar types: 55 h, against repairs of 3.4 h (README).
- `worth-lead:W` (`improve`, `tune-pm`, `tune-joint --objective`; Rust
  `Objective::WorthLead`) and `--worths-lead` (`worths_lead` in
  `ImproveOptions`, `JointTuning` and py): the hours are lead time, from the
  planned release, which a release limit lengthens while it cuts the cycle
  time. `SetGain` has the lead time (`lead_time_h`, `more_lead_h`). HVLM: by
  lead time one answer for W 1 to 30, the limit not binding (README).
- `tune-joint --worths W,..` (Rust `JointTuning.worths`, `JointTuned.worths`,
  `JointWorth`, `JointTrial::WorthPm`, `WorthRelease`; py `worths=`): the PMs
  and the release limit for each of several worths of an hour, with the lead
  time and the worth at which two are level. HVLM with scrap 0.03: the limit
  hardly binds below about 6.7 lots an hour; above it cycle time is bought
  with lots and lead time (README). `tune-joint` no longer repeats a
  simulation it has made; its results are the same.
- `improve --greedy N --worths W,..` (Rust `ImproveOptions.worths`,
  `Improvement.worths`, `WorthPoint`; py `worths=`): the set for each of
  several worths of an hour in one run, the best of all sets built, with the
  worth at which one set is level with the next and its 95 % interval
  (`SetGain::level`, `level_ci95`, `level_settled`). HVLM with scrap 0.1:
  two sets for W 1 to 30, level at 4.4 lots an hour (3.6 to 5.2, README).
- `improve`, `tune-pm`, `tune-joint --objective worth:W` (py `"worth:W"`;
  Rust `Objective::Worth`, which costs `Objective` its `Eq`; `Gain.worth`,
  `GreedyStep.added_worth`): lots shipped plus W lots for each hour of cycle
  time saved, in one figure. The other objectives are unchanged. HVLM with
  scrap 0.1: `worth:1` ships as many lots as `shipped` with a cycle time 18 h
  shorter, at 0.03 it builds the same set (README).
- `improve`, `load-curve` and every command that takes levers: `failures:F`
  (the type's failure rate at every age times F, 0 for none) and `scrap:F`
  (its `scrap_on_failure` times F; Rust `Lever::Failures`, `Lever::Scrap`).
  Not among the default levers. HVLM with scrap 0.1: a set built with them by
  lots ships 485 a year more than one built by cycle time, which never takes
  them; at 0.03 the two are level. `shipped-first` does not reach the scrap
  levers either: 432 lots fewer than `shipped` at 0.1 (README).
- `improve ... --greedy N --rerank K` (py `rerank=`; Rust
  `ImproveOptions.rerank`): the greedy build runs the next K levers on top of
  the set and tries the one that adds most there, not the one best alone.
  Without it nothing changes. HVLM with scrap: by lots at p 0.03 a set that
  ships 120 lots a year more; the sets by cycle time and `shipped-first` were
  as good already (README).
- `improve ... --greedy N --max-seeds K` (py `max_seeds=`; Rust
  `ImproveOptions.max_seeds`): a step the greedy build cannot decide gets
  more seeds, up to K. Without it nothing changes. HVLM with scrap, 10 to 30
  seeds: at p 0.1 `shipped-first` no longer falls 52 lots a year short of
  `cycle-time`, at 0.03 `cycle-time` builds as good a set for half the cost;
  `shipped` ships 84 lots fewer there (README).
- `improve --objective shipped-first` (py `"shipped_first"`): lots decide
  where clear, hours where not; with costs the greedy build goes by hours
  per cost and the lots decide what stays. The other objectives are
  unchanged. HVLM with scrap: the lots of the cycle-time set for half the
  cost at p 0.03, 45 lots a year fewer at 0.1 (README).
- `improve ... --refine N --refine-seeds K` (py `refine_seeds=`, a step's
  `checked`; Rust `ImproveOptions.refine_seeds`, `RefineStep.checked`): a
  change that only saves cost is run on K seeds before it is made. Without
  it nothing changes. HVLM, K 30: the set at a budget of 10 no longer loses
  4 h; at 20 the refining gains 10 h, at 30 it still changes nothing.
- `tune-pm` / `tune-joint --objective shipped-first` (py
  `"shipped_first"`, Rust `Objective::ShippedFirst`): lots shipped decide
  where their paired difference is clear, the cycle time where it is not.
  HVLM with scrap: ships as many lots as the better of the other two
  objectives at p 0.03 and at 0.1 (README).
- `tune-pm` / `tune-joint --objective shipped` (py `objective=`, Rust
  `PmTuning.objective`): keep a PM change for the lots it ships more, not
  the cycle time it cuts; `tune-joint` then holds the limit to the lots the
  PMs gained. The confirmations print the difference in lots. HVLM with
  scrap: 32 lots a year more than the cycle-time search at p 0.1, 69 fewer
  at 0.03 (README).
- `EquipmentType.scrap_on_failure` (schema 0.57.0): the probability that a
  failure during processing scraps the job's lots; event `lot_scrap`, KPI
  `lots_scrapped`, `RateRun.scrapped`, `LoadPoint.added_scrapped`. Without
  it nothing changes. HVLM with strong wear-out: a PM grace of 0.5 gains no
  lots at 3 % and loses 169 a year at 10 % (README).
- `load-curve` and `keep-up` runs count the window's tool failures and the
  tool-hours in PMs and under repair (`RateRun.failures`, `pm_h`, `down_h`;
  `LoadPoint.added_failures`, `saved_pm_h`, `saved_down_h`). With them, what
  `grace` costs when PMs prevent failures: HVLM with strong wear-out keeps
  68 to 75 % of the gain (README).
- `Maintenance.grace` (schema 0.56.0): the share of its interval a PM may
  run over to wait for one that covers it; lever `cover:G`. Without it
  nothing changes. HVLM, all types, on top of covering: 35 h and 154 lots
  more at 0.3, 68 h and 319 lots at 0.5, next to nothing at 0.2.
- PMs that include others (schema 0.55.0): `Maintenance.covers` names the
  plans whose work a PM does too; they count their interval from it. Lever
  `cover` in `improve`, `load-curve` and `keep-up`. Without it nothing
  changes. HVLM, all types: 85 h and 449 lots if the quarterly PM covers the
  monthly one and that the weekly one, 50 h of it from the quarterly.
- `improve ... --greedy N --refine M` (py `refine=`, `refined`): up to M
  changes to the finished set: levers out or cut back where that does not
  clearly lose, then others added or traded in where that clearly gains.
  HVLM: 7 h and 48 lots more at a budget of 20, nothing at 30, and at 10 a
  set cheaper by 1 that loses 4 h on later seeds.
- Merged PMs (schema 0.54.0): `EquipmentType.pm_merge` (`PmMerge` window,
  saved_h) does the plans that are due, and shorter ones due soon, in one
  stop; levers `merge:W:H` (Rust `Lever::Merge`) in `improve`, `load-curve`
  and `keep-up`. Without it nothing changes. HVLM: two hours saved per PM
  joined change next to nothing; where the longer PM covers the shorter
  one's work, all types together save 76 h and ship 377 lots more.
- `improve`, `load-curve` and `keep-up` levers `split:N:H` (Rust
  `Lever::Split`): every PM in N parts, N times as often, for the same PM
  time plus H hours a part. HVLM: four parts save a sixth of what a quarter
  off the planar PMs does; with an hour more a part they cost 70 h.
- `wafertwin improve ... --budgets B,.. --price-factors 0.5,2` (py
  `price_factors=`, Rust `ImproveOptions.price_factors`,
  `Improvement.prices`, `PriceCase`, `price_shares`): the budgets' sets
  built again with one kind of lever cheaper or dearer, and under how many
  of the prices each lever is bought. HVLM: the planar PMs and the
  implanters' setups hold at nearly any of them.
- `--budgets` takes for each budget the best set it can pay of all that the
  builds under every budget and price kept on their way, not only its own
  build's end (Rust `BudgetPoint.own_build`, py `own_build`): a lower price
  no longer gives a worse set.
- `wafertwin improve --greedy N --levers pm:0.75,pm:0.5,pm:0.25`: several
  factors of one lever are depths of one cut. The greedy build gives a
  type one of them; a deeper one takes the place and the cost of the
  shallower (Rust `GreedyStep.replaces`, py `replaces`). Changed: they
  were pulled on top of each other (x 0.5 and x 0.25 gave x 0.125). With
  one factor per lever nothing changes. HVLM: a quarter off the planar PMs
  gives most of what halving them does, past half nothing more.
- `wafertwin improve --greedy N --cost ... --budgets 4,10,20` (py
  `budgets=`, Rust `ImproveOptions.budgets`, `Improvement.curve`,
  `BudgetPoint`, `SetGain`): the set each budget buys, what it gains and
  adds to the budget before, on the `--confirm-seeds` too.
- `wafertwin improve --greedy N --confirm-seeds M` (py `confirm_seeds=`,
  Rust `ImproveOptions.confirm_seeds`, `Improvement.confirmed`,
  `ConfirmedSet`, `TrimmedSet`): the kept levers stacked again on M later
  seeds, which of them clearly add there too, and the set of those alone.
  HVLM at 95 % of the plan: all seven levers of a set hold on 20 seeds.
- `wafertwin load-curve SPEC --line NAME=TYPE=LEVER+...` (py
  `_engine.load_curve`, Rust `load_curve`, `LoadCurve`, `LoadCurves`,
  `LoadLine`, `LoadPoint`): lines at the same release plans, lots
  shipped, cycle time and WIP paired by seed with the line as given.
  HVLM 360 days: up to 0.90 of the plan the improved lines only gain
  cycle time, at 1.00 they ship 685 to 846 lots more in half a year.
- `wafertwin improve --objective shipped` (py `objective=`, Rust
  `ImproveOptions.objective`, `Objective`, `GreedyStep.added_shipped`):
  rank and build by lots shipped more; `--release-factor F` (all
  commands, `Options.release_factor`, py `release_factor=`) loads the
  planned line F times as much. HVLM 540 days, fresh seeds: five
  halvings (cost 10) ship as much of the full plan as the cycle-time set
  of cost 42 (+53 +/- 65 lots).
- `wafertwin keep-up SPEC` (py `_engine.keep_up`, Rust `keep_up`,
  `KeepUp`, `KeptUp`, `RateTrial`, `RateRun`): the largest factor on
  every product's wafer starts the line keeps up with (the window's
  shipped >= 1 - slack of its released), stepped down then bisected;
  `--base` as `improve`'s. The window is the last half of the horizon;
  each factor shows the 95 % interval of its ratio (`RateTrial.ci95`,
  `clear`), `--max-seeds K` (py `max_seeds=`) adds seeds while it holds
  the threshold, and `KeptUp::clearly_kept` / `clearly_over` bound the
  answer; `--confirm-seeds M` (py `confirm_seeds=`,
  `KeptUp.confirmed`, `confirmed_kept`) checks it on M later seeds. HVLM
  360 days, 20 later seeds: as given 0.894, five halvings 0.900.
- `wafertwin improve --base TYPE=LEVER+TYPE=LEVER` (py `base=`, Rust
  `ImproveOptions.base`): pull a set first and measure everything on
  that line, for the next bottleneck behind it. HVLM 360 days on the
  priced set: Dielectric_FE_130 tool, Planar_BE_75 PMs x 0.5, Implant_90
  tool, Planar_FE_77 tool add 47.4 h and 206 lots.
- `WAFERTWIN_THREADS=N` caps the threads of the simulation searches
  (`wafertwin_cli::threads`): each run holds its own line, so long
  horizons on many threads can run out of memory.
- `wafertwin fit --plan-restoration-of KEY=R` (repeatable; Rust
  `FitRun.plan_restorations`): plan one key's PM at a restoration of
  its own, over `--plan-restoration`; without either a key's plan uses
  its known restoration (`--restoration-of`) before the fit's. HVLM
  litho (shape ~2, repair 10.8 h): a PM restoring fully pays below
  ~4 h, the seen r 0.5 only at 1 h.
- `wafertwin fit --restoration-of KEY=R` (repeatable; py
  `restorations={key: r}` on `fit_failures` and
  `select_failure_models`; Rust `FitOptions.restorations`,
  `SelectOptions`, `AnalyticsError::UnknownKey`): a known restoration
  per key; with `--select` the key compares the two clocks at it.
  `select_failure_models_with` takes `&SelectOptions` (criterion,
  restorations). HVLM seeds 0-2, the spec's restorations: exponential
  groups' interval holds 1 on 279 of 294 (AIC 267, BIC 272), litho's
  holds 2 on 19 of 21 (17).
- `wafertwin_analytics::AnalyticsError` is `#[non_exhaustive]`.
- `wafertwin fit --select --criterion bic` (py
  `select_failure_models(criterion="bic")`, Rust
  `select_failure_models_with`, `Criterion`, `ModelChoice.bic`,
  `SelectedFit.criterion`): the PM reading by BIC (parameters x
  ln(failures) - 2 log-likelihood). HVLM seeds 0-2: exponential groups
  p < 0.05 27 -> 23 of 294, interval holds 1 267 -> 272; litho keeps
  its restoration on 13 of 21 groups instead of 15.
- `wafertwin improve` (py `_engine.improve`, Rust `improve_line`,
  `ImproveOptions`, `Lever` tool | setups:F | repairs:F | pm:F, `Gain`,
  `Improvement`): one tool more per type, or its setup times, mean repair
  time or PM durations scaled, paired by seed as `downtime`. HVLM: a tool more helps clearly on 4 of 106 types
  (Planar_FE_77 +10.5 h, implanters +3.7 to +4.8); halving the
  implanters' setups +4.6 to +6.3 h; halving Planar_FE_77's PMs +9.0 h,
  PMs x 0.5 clear on 3 of 105 types, repairs x 0.5 on 1. `--combo
  T=L+T=L` (py `combos`, Rust `ImproveOptions.combos`, `Combo`,
  `parse_combo`): levers together vs the sum of their parts alone, paired.
  HVLM: different groups add up (Planar_FE_77 PMs + implanter setups
  halved +26.9 +/- 2.1 h vs parts +25.2), one group overlaps
  (Planar_FE_77 tool + PMs -9.2 +/- 4.5 h vs the sum). `--greedy N`
  (py `greedy`, Rust `ImproveOptions.greedy`, `GreedyStep`): the levers
  clear alone, most gain first, each pulled on top of the set and kept
  while it clearly adds. HVLM 10 seeds: 5 of 11 kept (Planar_FE_77 tool,
  the implanters' setups, Implant_128 tool), +32.2 +/- 4.2 h, +91 lots.
  `--cost [TYPE=]LEVER=C`, `--budget B` (py `costs`, `budget`): the build
  by gain per cost within a budget. HVLM, a tool 10 and a halving 2: five
  halvings for 10 save 29.9 +/- 3.9 h; no tool adds after them.
  `--tune workload|conwip` (py `tune`, `max_loss`, `tolerance`; Rust
  `ImproveOptions.tune`, `TunedSet`): the release limit searched on the
  line as given and with the set, the set's against the given line's
  output. HVLM: lead time 715.2 -> 685.7 h, best without control; the
  tightest limit at the old output (109 h) cuts CT to 616 h, lead 713 h.
- Dispatcher `lsm` (least setup, most lots): `ls`, but when every lot
  needs a setup, the state most lots wait for. `QueueEntry.setup` (Rust
  plugin API and Python `QueueEntry`): the setup state a lot's step
  needs. HVLM: lsm - ls +0.9 +/- 3.0 h (10 seeds, paired), no gain.
- `wafertwin tune-pm --campaigns` / `tune-joint --campaigns` (py
  `campaigns=True`, Rust `Knob::Campaigns`, `scale_campaigns`): the PM
  search on the setup campaigns' minimal runs. HVLM: no effect under the
  spec's `ls` dispatching (bit-identical events); under FIFO, longer
  campaigns (21/21/10.5 runs) cut CT by 42.0 +/- 6.0 h, to where `ls` is.
- `wafertwin downtime --causes setups` (py `causes=["setups"]`, Rust
  `Cause::Setups`; the default now prices all three): a type's setup
  matrix becomes a zero change into each setup state its steps need.
  HVLM 90 days, staggered, 10 seeds: setups cost +34.0 +/- 3.8 h and 124
  lots, three implanter groups ~8-10 h each.
- `wafertwin fit --select` (Rust `wafertwin_analytics::select_failure_models`,
  `ModelChoice`, `SelectedFit`; py `analytics.select_failure_models`):
  per group the PM reading (clock stops / runs, restoration fitted / 0)
  of least AIC; a group with failures due during PMs gets no stopped
  reading. `FailureFit.failures_in_pm` (serde default 0). HVLM 3 seeds:
  exponential groups judged ageing 13.3 -> 9.2 %, their shape interval
  holds 1 in 87.4 -> 90.8 %; litho keeps its wear-out (20 of 21).
- `wafertwin fit EVENTS` (Rust `wafertwin_cli::fit_events`,
  `read_event_file`): failure fits and PM plans per tool group from an
  events.parquet / events.jsonl / run folder, with the mean repair and
  PM hours seen (`wafertwin_analytics::down_times`, py
  `analytics.down_times`) or `--mttr-h` / `--pm-h`; `--out` JSON. Fits
  and plans run per key in parallel (HVLM 90 days 41 -> 12 s, same
  output). HVLM litho (Weibull 2, r 0.5): shape 2.22, restoration 0.50
  on average, repair hours 1.01 x the spec's (median).
- `tune-joint --from-plan` (py `tune_joint(from_plan=True)`): each
  round's PM search starts from fitted plans, as `tune-pm --from-plan`.
  HVLM litho with staggered PMs: 124.5 h and CT -60.0 +/- 7.2 h in 12
  min, against 130.0 h and -51.5 +/- 9.0 h in 26 min without it.
- `Scenario.pm_stagger` (schema 0.53.0; CLI `--pm-stagger`, py
  `pm_stagger=True`): the k-th of a group's n tools starts k/n of the way
  into each counter- or time-based PM interval instead of at zero, where
  a group's PMs fall due together. This explains why taking the
  failures away lowered HVLM's output: failures shifted the tools' PM
  counters apart. HVLM 90 days, 10 seeds: 2,684 -> 3,030 lots shipped,
  CT 785 -> 716 h; with it all failures cost +55.0 +/- 6.2 h and 205
  lots, all PMs +103.2 h. The PM searches with it: dropping every PM
  -103.6 +/- 20.2 h (was -170.6), the litho plan -6.5 +/- 9.5 h (was
  -12.2 +/- 3.9). HVLM 360 days, 5 seeds: 16,604 lots / 1,187 h without
  control (was 15,244 / 1,622), tightest workload limit 154.6 h (was
  183.9 h); at 192 h 2 % more lots and a shorter lead time than none.
- `wafertwin downtime` (Rust `wafertwin_cli::downtime_costs`,
  `DowntimeOptions`, `DowntimeCost`, `Cause`; py `_engine.downtime`):
  the cycle time and lots each cause of downtime (PMs, failures) costs
  per equipment type, by taking it away on the same seeds. HVLM: all PMs
  +172.6 +/- 3.1 h, all failures +3.0 +/- 4.8 h with 70 lots fewer
  shipped without them (not explained yet).
- `tune-pm --from-plan` plans PMs counted in wafers at the rate the
  type's tools processed them in the planning run (`PmTuned.wafers_per_h`,
  py `wafers_per_h`). HVLM, all 105 PM types: 88 `no_ageing`, 17
  `no_gain`.
- `tune-pm --from-plan` (py `tune_pm(from_plan=True)`,
  `PmTuning.from_plan`): the search starts from PM plans fitted to a run
  with the PMs as given; `PmTrial.planned`, `PmTuned.plans`. HVLM: the
  plan alone (`--passes 0`, 7 runs) cuts CT by 12.2 +/- 3.9 h on 5 later
  seeds, more than the 129-run search (-7.8 h).
- `plan_pm`: a PM interval from a failure fit (Rust
  `wafertwin_analytics::plan_pm`, `PmPlanOptions`, `PmPlan`, `PmAdvice`;
  py `analytics.plan_pm`, `_engine.plan_pm`): one tool's failure clock
  run on as the simulator runs it, the interval of highest availability.
  HVLM litho: no PM pays (6.65 h restoring half vs 11.8 h repairs); the
  plan cuts CT by 8.1 +/- 2.4 h over 5 seeds, as tune-pm's search did.
- `FailureFit.ageing_p`: one-sided p-value of wear-out (shape > 1)
  against random failures by the signed-root likelihood ratio. HVLM
  exponential groups at a known restoration: 5.3 % below 0.05 (fitted
  restoration 8.4 %); all 21 litho Weibull 2 fits below 3e-4.
  `wafertwin_numeric::math::erfc`.
- `fit_failures` takes a known PM restoration: `restoration=r` (py
  `analytics.fit_failures`, `_engine.fit_failures`), Rust
  `FitOptions.restoration`. At shape 1 a fitted restoration is not
  identified and made the shape interval too narrow (HVLM exponential
  groups: 1 inside 92 %); fixed at the truth, 96.5 %.
- `fit_failures` reads a failure shown at the end of a PM as due
  somewhere in the PM (interval-censored between the ages at its start
  and end) instead of at its end; fits with such failures change (with
  `pm_clock="runs"`, 8 h PM every 24 h of running: shape 3.78 -> 3.13,
  true 3). Fits without them keep their bits. `wafertwin_numeric::math::expm1`.
- `fit_failures` reads PMs as the simulator runs them without
  restoration when asked: `pm_clock="runs"` (py `analytics.fit_failures`,
  `_engine.fit_failures`), Rust `fit_failures_with(events, key_of,
  &FitOptions)` with `PmClock::Stops` (default, as before) or `Runs`
  (a PM's hours age the tool).
- `tune-joint` compares trials with the baseline seed by seed: the
  baseline runs on every seed a trial may get (`--baseline-seeds`, py
  `baseline_seeds=`, `JointTuning.baseline_seeds` for more), and a trial
  ships enough when its mean of lots shipped minus the baseline's on the
  same seeds is at least -max loss of the baseline's mean.
  `Tuning.target_by_seed` / `PmTuning.target_by_seed` (paired targets,
  before `target_shipped`). With `--max-seeds` this changes the result;
  HVLM exposure: 119.2 -> 124.5 h (README).
- `wafertwin tune-joint` / `wafertwin_cli::tune_joint` / `_engine.tune_joint`:
  PM intervals and the release-control limit searched in turn against
  one output target (1 - max loss of the spec's PMs without control);
  `--confirm-seeds` reruns the baseline, the spec's PMs at the limit found
  and the best. `Tuning.target_shipped` / `PmTuning.target_shipped` (an
  absolute output target). Run option `--equipment FILE`
  (`Options.equipment`, `equipment_from_json`, py `equipment=`): tuned
  equipment types replace the spec's after the capacity plan. HVLM:
  joint best confirmed at CT -88.5 h, lead +14.4 h, output held with
  `--max-seeds`; the tuned PMs cut the lead time ~10 h at the same limit.

- `--max-seeds K` for `wafertwin tune` / `tune-pm` (`Tuning.max_seeds`,
  `PmTuning.max_seeds`, py `max_seeds=`): sequential paired comparisons,
  N seeds more while the 95 % interval of the seed-by-seed difference holds
  its threshold; tune-pm keeps a change only when clearly better.
  `wafertwin_cli::paired_difference`; the CLI prints seed counts and the
  confirmation's paired difference. HVLM exposure PMs: 3 changes kept,
  confirmed -6.1 +/- 5.1 h paired, at ~4x the runs.

- `wafertwin tune-pm` / `wafertwin_cli::tune_pm` / `_engine.tune_pm`:
  PM intervals searched by simulation, type by type, factors on the
  intervals of plans by time or wafers (0 drops them), the shortest mean
  cycle time within an output loss; `--confirm-seeds` reruns the PMs as
  given and the best on fresh seeds. HVLM exposure tools: a search on 3
  seeds claimed 14 h, confirmed 8 h (+/- 7-10 h).

- Schema 0.52.0: `ProcessDrift.apc_lag_days` (not with `apc`): run-to-run
  control as a lag, the drift adds `rework_per_day` x L x (1 - exp(-days /
  L)) and levels off at `rework_per_day` x L; `at_drift` PMs above that
  level never fall due. `ApcShare.lag_days` calibrates it from a linked
  sensor's APC (mini fab, weight 0.05: 0.7-1.4 days; fewer reworks than
  the share with the same mean, 59 vs 69).

- Schema 0.51.0: `ProcessDrift.sensor` and `sensor_change` link the
  drift to one of the type's sensors, which then ages `rework_per_day` x
  `sensor_change` a day (its own `aging_per_day` must stay 0).
  `wafertwin_sensors::drift_apc_shares` / `sensors.drift_apc_shares`
  turns that sensor's APC into the drift's `apc` share (mini fab, weight
  0.05 to 0.3: 0.74 to 0.98).

- `wafertwin_analytics::fit_failures` / `analytics.fit_failures`: Weibull
  shape, scale and PM restoration (Kijima type I) fitted per tool group by
  maximum likelihood from an event stream, with profile-likelihood 95 %
  intervals (`FailureFit`). On simulated runs it gives back the drawn
  values (restoration 0.5 -> 0.50 mean over 6 runs, shape 3 -> 3.01).
- Fixed in the simulator (affects only PMs with `restoration` or
  `as_good_as_new`): a PM due as another ended set the age to 0 instead of
  restoring its share again, and a PM starting as a repair ended took its
  share off the age before the failure and let a failure through during
  the PM. The failure clock now restarts at a repair or maintenance end
  before the tool is handed on, and at a PM end before the next PM starts.
  HVLM (litho restoration 0.5): the drift-triggered PM now beats the
  weekly one on every seed (781.1 / 778.2 vs 786.4 h).

- Schema 0.50.0: `Maintenance.restoration` (0 < r <= 1, not with
  `as_good_as_new`): imperfect maintenance, Kijima type I. The PM takes
  that share off the tool's virtual age; the next failure is drawn from
  the failure distribution given the age left
  (`wafertwin_equipment::sample_residual_ttf_h`). Restoration 1 gives the
  same events as `as_good_as_new`. Mini fab: below 0.5 no PM interval
  beats no PM; from 0.75 the 72 h optimum holds.

- Schema 0.49.0: `Maintenance.as_good_as_new` (default false): the PM
  cancels the failure due and a new time to failure is drawn at its end,
  so Weibull wear-out failures become rarer. Mini fab, Weibull types,
  1 h PM every 72 h: failures 45 -> 13. HVLM (litho Weibull shape 2,
  drift): the drift-triggered PM still beats the weekly one (777.3 vs
  783.6 h).

- Schema 0.48.0: `Maintenance.at_drift`, a PM plan due when the tool's
  process drift (ADR 0009) adds that rework probability; one of
  `every_h`, `every_wafers` and `at_drift`, the last needing the type's
  `drift`. Any renewal restarts it. Capacity counts it as a PM every
  drift interval plus its duration. Mini fab, 1 % a day: as good as the
  best fixed interval (CT 14.11 vs 14.13 h); with APC 0.5 slightly better
  with fewer PMs (13.98 h, 51 PMs vs 14.02 h, 72).

- Schema 0.47.0, ADR 0009: `EquipmentType.drift` (`ProcessDrift`:
  `rework_per_day`, `max_rework` default 0.5, `apc` 0..1). From a tool's
  last repair, PM or predictive maintenance its process drifts: rework
  loops it runs in rework with base + rate x days x (1 - apc), capped. A
  loop may name `rework_to` without a probability (drift alone); the
  `rework` event carries the probability for drifting tools. Off by
  default; the goldens hold. Mini fab, 1 % a day: CT 13.58 -> 14.46 h,
  APC 0.9 13.65 h, a weekly PM 13.91 h.

- Schema 0.46.0: `Scenario.batch_wait_weight` (default 0; needs
  `batch_policy` look_ahead): look-ahead batching adds W tool minutes per
  lot-minute the lots wait for the due ones. CLI `--batch-wait-weight W`,
  Python `run(batch_wait_weight=)`. Large fab CT -0.5 % at W 3; HVLM
  within the seed spread.

- Schema 0.45.0: `Scenario.look_ahead_steps` (default 1; needs
  `batch_policy` look_ahead). Look-ahead batching counts lots up to that
  many steps back, due at their forecast arrival (queue, process and move
  minutes of the steps between). CLI `--look-ahead-steps N`, Python
  `run(look_ahead_steps=)`. No measurable gain on the mini, large and
  HVLM fabs (HVLM seeds 0-2: CT 787.7 h at 1 step, 785.5 h at 3).

- Fix: `widen_at_ports` also widens at bay ports (`port-{bay}`, junctions
  on SMAT2022 rails) and stockers, where outward intrabay rides unload;
  the bay entries were left one lane. HVLM, 4 vehicles a bay, seeds 0-2:
  2,517 lots shipped (two lanes everywhere 2,551, free 2,546).
- Schema 0.44.0: `AmhsEdge.lanes` (None: the scenario's
  `RailBlocking.lanes`) and `wafertwin_amhs::widen_at_ports(graph, n)`,
  CLI `--port-lanes N`, Python `run(port_lanes=)`: lanes only where
  vehicles stop to load. HVLM, 4 vehicles a bay, ports on the intrabay
  rail: 2,514 lots shipped (one lane 2,348, two everywhere 2,568) with a
  second lane on a quarter of the rail.

- Schema 0.43.0: `RailBlocking.lanes` (default 1). Every edge has that
  many one-way lanes: room for that many times the vehicles, and a
  vehicle loading on the line is overtaken while a lane is free. CLI
  `--lanes N`, `--intrabay-lanes N`; Python `run(lanes=,
  intrabay_lanes=)`. HVLM, ports on the intrabay rail, 4 vehicles a bay:
  2,348 -> 2,568 lots shipped, CT 846.6 -> 805.5 h, as without blocking.

- Schema 0.42.0: `RailBlocking.single_track` (default false). A two-way
  rail is one track: a vehicle reserves the run of two-way edges ahead
  for its direction and waits while an oncoming one holds it, on the
  main line (CLI `--single-track`) and the intrabay rails
  (`--intrabay-single-track`); Python `run(single_track=,
  intrabay_single_track=)`. Large generated fab: at most ~1 h CT, less
  than loading on the rail.

- Viewer: scene.json `intrabay_vehicles` (only with them): each bay
  vehicle's runs `[t0, t1, loaded, [[x, y], ...]]` along the rail, drawn
  as small teal boxes; `?t=H` opens the viewer paused at hour H. No schema
  change; the scene parity cases hold (the key is absent without bay
  vehicles). wafertwin-viewer now depends on wafertwin-amhs.
- Schema 0.41.0: `Scenario.intrabay_blocking` (a `RailBlocking`, needs
  `intrabay_vehicles`) and event kind `intrabay_arrive` (value = minutes
  blocked), `Intrabay.mean_blocked_min`. Each bay's own vehicles block
  each other on the intrabay rails, edge by edge, optionally loading on
  the rail. CLI `--intrabay-blocking M`, `--intrabay-ports-on-line`,
  Python `run(intrabay_blocking_m=, intrabay_ports_on_line=)`. The events
  fixture gets an `intrabay_arrive` line. HVLM: spacing alone costs
  nothing, loading on the rail costs 4 vehicles a bay 8 % of the output.
- Fix: with ports on the line, a vehicle woken to enter a freed edge
  while it stood behind a loading one kept the place, so those waiting
  after it waited for an empty edge and the run stopped with a rail
  deadlock of one vehicle. A freed edge now wakes waiters while it has
  room (main line and intrabay; the goldens hold).
- Schema 0.40.0: `Apc.baseline_jobs` (needs `alarm_correction`): the
  correction after that many jobs from the start or a PM or repair is the
  tool's baseline, and the correction alarm watches the change from it
  (value = the change), so a tool's own offset raises none. Mini fab,
  baseline 10 jobs: false-alarm maintenances 21 / 22 / 19 -> 7 / 8 / 11
  at the same detection.
- Schema 0.39.0: `Scenario.intrabay_vehicles` (per bay; not with
  `deliver_to_tool_bay`), event kind `intrabay_move` (value = minutes
  waited), `Kpis.intrabay`. Each bay's own vehicles carry lots between the
  bay's port and the tools' load ports, first come first served, the
  nearest free one. CLI `--intrabay-vehicles N`, Python
  `run(intrabay_vehicles=)`. The events fixture `events_sample.jsonl`
  gets an `intrabay_move` line (it covers every kind). HVLM, 39 bays of
  ~37 tools: 1 or 2 vehicles a bay jam the line, 4 or more match riding
  without vehicles.
- Schema 0.38.0: `Apc.alarm_correction`, an alarm `{sensor}:apc` when the
  run-to-run correction reaches it (once until the next PM or repair), so
  condition monitoring can be calibrated from the controller's effort
  (ADR 0002/0007: the simulator still knows no sensors).
- Fix: APC no longer moves its correction by the deviations of a job a
  failure cut short, and resets at a PM or repair before a job's update.
- Schema 0.37.0: `Scenario.pre_dispatch` (needs `deliver_to_tool_bay`,
  not with `send_to_free_tool` or `bay_buffer`). At its move's start a lot
  for a group standing in several bays is bound to the tool ready for it
  first and goes to that tool's bay; only that tool runs it (through the
  LTL dedication path), until a failure, maintenance or PM of the tool lets
  it go. CLI `--pre-dispatch`, Python `run(pre_dispatch=)`. HVLM, 500
  vehicles, 90 days, seeds 0-2: moves -14 %, lots shipped +1 %, cycle time
  unchanged.
- The CLI (and Python `run`) validates the scenario it builds: e.g.
  `--send-to-free-tool` without `--deliver-to-tool-bay` is an error now.
- Schema 0.36.0: `AmhsGraph.vehicle_accel_m_s2` and `vehicle_decel_m_s2`
  (deceleration defaults to the acceleration and needs one). Every AMHS
  trip starts and ends at a standstill (`AmhsGraph::ramp_min`, trapezoidal
  or triangular profile) in travel times, empty runs, intrabay times, the
  stocker choice and, with rail blocking, as a later start. The SMAT2022
  import reads `ACCELERATION` and `DECELERATION`; CLI `--vehicle-accel`,
  `--vehicle-decel`; Python `run(vehicle_accel_m_s2=, vehicle_decel_m_s2=)`.
  Unset: unchanged (goldens hold). HVLM on SMAT rails, 500 vehicles, 90
  days: mean move 3.17 -> 3.23 min, CT within the noise.
- Docs: monitoring calibrated under APC (mini fab, 60 days, seeds 0-2).
  Weight 0.05 cuts false-alarm maintenances 52 / 33 / 56 -> 7 / 6 / 10 and
  `predictive`'s cycle time by ~0.13 h; with a PM every 12 h
  `predictive-pm` no longer beats `predictive`.
- Schema 0.35.0: `SensorSpec.apc` (`Apc`: `weight`, `max_correction`),
  run-to-run control in the sensor synthesis. After each job an EWMA
  correction moves by `weight` x the job's mean deviation from the
  targets; readings in the drift states show the corrected process; a PM
  or repair resets it. Mini fab, 60 days, APC on every sensor: false
  alarms 49 -> 7 / 4 / 3 at weight 0.05 / 0.1 / 0.3, failures detected
  67 -> 68 / 67 / 10 of 68, shorter leads.
- Schema 0.34.0: `Scenario.send_to_free_tool` (CLI `--send-to-free-tool`,
  Python `run(send_to_free_tool=)`; needs `deliver_to_tool_bay`, not with
  `bay_buffer`). A lot bound for a group that stands in several bays goes
  to the bay of a free tool there when none is free in the group's bay; a
  free tool takes lots in its own bay first; only lots not yet in the
  tool's bay ride on after track-in. HVLM, 500 vehicles, 90 days, seeds
  0-2: moves -5 %, output and cycle time unchanged.
- Schema 0.33.0: `SensorFault.common` names a common cause. The sensors of
  a tool whose faults name it fail at the same times (one stream
  `fault:common:{name}` per tool), each in its own kind; they need the
  same `per_week` and `duration_h` (checked on the equipment type).
- Maintenance policies with context (no schema change): `AlarmContext`
  adds `tools`, `tools_up`, `pm_in_min` (to the tool's next time-based PM),
  `lead_h` and `alarm_age_min`; `MaintenanceAction` (now
  `#[non_exhaustive]`, no longer `Eq`) adds `WithPm` (maintain in the next
  PM, which takes the longer of the two) and `Defer(min)` (ask again
  later, unless the tool fails or is maintained). Built-ins
  `predictive-pm` (with the PM when it comes within the lead time) and
  `predictive-defer` (wait up to half the lead while the queue holds more
  lots than tools up). Python policies get the new keys and may answer
  `"with_pm"` or `("defer", minutes)`. Mini fab, 60 days, calibrated
  monitoring, a 1 h PM every 12 h: `predictive` CT 13.63 h / availability
  90.9 %, `predictive-pm` 13.46 h / 91.2 %, `predictive-defer` as
  `predictive`.
- Schema 0.32.0: sensor fault kinds `noise` (a burst with
  `SensorFault.noise_std` more noise, from a stream of its own, so the
  readings outside bursts stay the same) and `dropout` (no readings, so no
  limit checks). KPI `GroupKpi.false_alarm_maintenances`: predictive
  maintenances whose tool's latest condition alarm was a false one (mini
  fab, 60 days, monitoring calibrated from the sensor alarms: 52 of 131).
- Python `_engine.tune(spec, control=, max_loss=, tolerance=, seeds=,
  progress=, **run options)`: `wafertwin tune` from Python, JSON out
  (trials with runs and `ci95`, `tightest`, `best`); `progress` gets each
  trial as it ends. `_engine.run_options(...)` holds the keywords;
  `_engine.run(spec, out, **options)` takes them by keyword only.
- Schema 0.31.0: `Scenario.deliver_to_tool_bay` (CLI
  `--deliver-to-tool-bay`, Python `run(deliver_to_tool_bay=)`): a lot run
  on a tool outside its group's bay (SMAT2022 floors) is tracked in at the
  group's bay and then moves to the tool's bay, by vehicle under
  contention (else in the move time). The tool shows `LOAD` and starts
  when the job's last lot is there (plus the intrabay ride from that bay's
  port); a failure meanwhile delays the start to its repair. Without it,
  such lots ride the rails there without a vehicle, as before.
- Schema 0.30.0 (released in 0.3.0): `Scenario.transport_offset_min` (CLI `--transport-min M
  --transport-offset O`, Python `run(transport_min=, transport_offset_min=)`):
  with a fixed transport time each move takes a uniform time within M +/- O
  (stream `lots/transport`; plans such as look-ahead batching use the
  mean). The SMT2020 import notes the workbook's 7.5 +/- 2.5 min. Without an
  offset nothing changes.
- `wafertwin tune --seeds N` (`Tuning`, `tune_release_with`): every limit
  runs on N seeds in parallel; a limit ships enough when its mean does,
  and the report gives means +/- 95 % intervals (`Trial::runs`,
  `Trial::ci95`). `tune_release` stays the one-seed search.
- Docs: crate READMEs, metadata and runnable examples for docs.rs.

- Rust API (ADR 0008, breaking for Rust callers only): the canonical
  types, `EventKind`, the plugin contexts, `SimInput`, the CLI's
  `Options` and the KPI and result types are `#[non_exhaustive]`, so new
  fields and event kinds stop breaking other crates. Build them with
  `default()` (canonical types: required fields empty, the rest at their
  serde defaults) or `new(..)` (`SimInput::new`, `AlarmContext::new`) and
  set fields, or chain `.with(|x| ...)`. JSON, schemas and the Python API
  are unchanged.

- `wafertwin tune SPEC [--control workload|conwip] [--max-loss F]`
  (`wafertwin_cli::tune_release`): searches the release-control limit
  that cuts the cycle time most while shipping at least 1 - F (default
  1 %) of the lots shipped without control. It only simulates, brackets
  the limit and bisects (5 % or one lot). SMT2020, 360 days: HVLM 184 h
  (15,067 shipped, CT 1,604 -> 963 h, lead time 1,580 h), LVHM 200 h,
  HVLM_E 735 h, LVHM_E 437 h; each takes 11-13 runs.
- Schema 0.29.0: `Scenario.reserve_ahead` (CLI `--reserve-ahead`,
  Python `run(reserve_ahead=)`). A super hot lot holds a tool at its next
  step from its track-in at the current one (SMT2020's reservation), not
  only from its move there. The hold moves if the next step changes
  (rework, sampling) and ends when the lot ships. Test line: no wait at
  the next tool, the regular lots pay for the held time. On SMT2020 HVLM
  (90 days) it changes nothing to speak of: the super hot lots' 726 h are
  620 h of processing.

- SMT2020 import: LTL dedications given at the earlier step (pointing
  forward, as in all four published workbooks) are read; before they were
  all dropped with a note. Groups with setups and a `Least Setuptime`
  ranking dispatch with `ls`. The `Setup_Matrix_*` sheets are checked
  against the setup states (237 of 238 cells agree) instead of noted as
  not read. HVLM 90 days: 2,683 / 781.1 h -> 2,637 / 791.4 h.

- `--alarms-apart` (`Options.alarms_apart`, Python `run(alarms_apart=)`):
  sensor alarms go to `alarms.parquet` / `alarms.jsonl` (time order), the
  events file keeps only the simulator's events; KPIs and scene unchanged.
  With `--stream` there is no second pass: large fab, 365 days, 118 -> 97 s,
  peak 0.98 -> 0.59 GB.
- Docs: release control on the SMT2020 models. Since the PM import all
  four are overloaded and WIP grows without a limit. Over 360 days a
  workload or CONWIP limit keeps the output within 1-2 % and cuts the
  cycle time by 10-40 % (HVLM 1,604 -> 1,016 h at 200 h); on the `_E`
  models without a longer lead time. The old 180-day figure (8,910
  shipped, 578 h) predates PM.

- SMT2020 `_E` models: lot types without a release interval (engineering
  lots) take their release from the `Lotrelease ... Engineering` sheet. The
  listed lots' mean interval, mean wafers a lot and mean due allowance stand
  in for the list. Lot types with neither are left out and noted (before,
  the import failed). Fixture `smt2020_mini_e.xlsx`. All four SMAT2022
  models run; transport limits none of them (README).
- Rail speed limits (schema 0.28.0): `AmhsEdge.max_speed_m_s` (optional).
  `wafertwin_amhs::travel_path_m` is the fastest path in metres at the
  vehicle speed (a slower segment counts longer); the simulator,
  `travel_time_min` and `shortest_path_edges` use it, `shortest_path_m`
  stays the physical length. Without limits the results are equal to the
  last bit, so the golden streams hold. SMAT2022 links get their
  `MAX_SPEED` (curves 1 m/s): HVLM mean move 2.94 -> 3.17 min.
- Sensors from an index: `wafertwin_sensors::SensorIndex` (`new`, `push`,
  `finish`, `of`) holds what the readings need per tool and owns its texts;
  `for_each_reading_indexed` and `wafertwin_parquet::write_readings_indexed`
  read from it (`for_each_reading` and `write_readings` build one). The
  streamed CLI run pushes every event into it instead of keeping the
  sensors' events: 365 days peak 2.5 -> 1.0 GB, same output.
- Parquet events are read a column chunk at a time instead of as row
  records (`for_each_event`, `read_events`): the streamed 365-day run takes
  116 s instead of 136 s, with the same output.
- Groups in several bays: a tool placed outside its group's bay (the last
  placement's) keeps its own bay. Lots it ran leave from there, and its
  intrabay out time runs to that bay's port. Groups in one bay are
  unchanged, and so are the golden event streams. SMAT2022 HVLM over 90
  days with travel times only: 2,612 -> 2,663 lots shipped, CT 784.2 ->
  775.5 h (tests `crates/wafertwin-sim/tests/multibay.rs`).
- SMAT2022: `wafertwin_ingest::smat2022::read` reads the floor and OHT
  network of a SMAT2022 workbook into a `Layout` and an `AmhsGraph`.
  Intrabays become bays and equipment becomes placements. Rails are split
  at the ports: the first port of each tool, the stocker in-ports, and the
  `COMMIT` port as the line's start. Each bay gets a `port-{bay}` where the
  rail enters it. `wafertwin run SMT2020.xlsx --smat SMAT2022.xlsx` (Python
  `run(smat=)`) runs on them. Tool groups missing from the layout (`Delay`)
  are placed by `wafertwin_cli::place_unplaced` in the bay of the group most
  often run just before them. Synthetic fixture `smat2022_mini.xlsx` (with
  `make_smat2022_mini.py`); `WAFERTWIN_SMAT2022` tests a real workbook.
  HVLM over 90 days with 500 vehicles: 2,647 lots shipped, CT 780.8 h, a
  move takes 2.9 min.
- Port occupancy (schema 0.27.0): `BayBuffer.port_lots` (needs
  `hold_at_origin`; CLI `--port-lots N`, Python `run(port_lots=)`). Lots
  held at the origin take up the port of the tool they left, and a tool with
  a full port takes no job (state `BLOCKED`, `GroupKpi.blocked_share`). A
  circle of blocked tools waiting for each other's full bays stops the run
  with `SimError::PortDeadlock` (Python `RuntimeError`). Large spine fab, 30
  days, 1 lot per tool, 2 per port: -4 % output, CT +4 h.
- Event streaming: `wafertwin run --stream` (needs `--format parquet`;
  Python `run(stream=True)`). The simulator hands its events over in
  batches (`wafertwin_sim::run_with`, `STREAM_CHUNK`) into a temporary
  Parquet file and keeps only what the sensors need
  (`wafertwin_sensors::uses_event`). A second pass
  (`wafertwin_parquet::for_each_event`) merges in the alarms, writes
  `events.parquet` and feeds the KPIs through the new accumulator
  `wafertwin_analytics::Kpi` (`new`, `push`, `finish`,
  `finish_with_delivery`; `compute` and `with_delivery` use it). Same files
  byte for byte. Large synthetic fab, 365 days: peak 4.5 -> 2.5 GB, time
  101 -> 136 s.
- Memory: `SimEvent`'s text fields are shared `Arc<str>` (`wafertwin_core::Name`;
  JSON and schema unchanged; Rust API: `Option<Name>` instead of
  `Option<String>`). The simulator and the Parquet/JSONL readers intern them
  (`wafertwin_core::Interner`), and `merge_alarms` merges in place. Large
  synthetic fab, 365 days: peak 9.9 -> 4.6 GB, simulation 4.5 -> 2.5 s,
  same output.
- Origin holding (schema 0.26.0): `BayBuffer.hold_at_origin` (CLI
  `--hold-at-origin`, Python `run(hold_at_origin=)`): a lot for a full bay
  waits where it is (the bay it left, or the start) instead of in a
  stocker, and moves to its bay when a place frees; no stocker needed.
  `store`/`retrieve` events at that location. Large spine fab: 8 % fewer
  moves at 1 lot per tool, same cycle time.
- AMHS from IFC: `read_ifc` reads rails (`ObjectType` `RAIL` / `RAIL2`,
  `Axis` polyline), ports and stockers (`PORT`, `STOCKER`) into
  `FloorPlan.amhs`, as `read_dxf` does (`IfcAmhs` for other names);
  `write_ifc(amhs=)` writes them as `IfcTransportElement`. The mini fab's
  `floorplan.ifc` now carries its AMHS.
- Python maintenance policies run in the engine: `sim.run` passes the
  scenario's `maintenance_policy` when it is registered from Python; the
  engine calls `on_alarm(alarm)` per condition alarm. An exception or an
  answer other than `ignore`/`after_job`/`now` stops the run
  (`RuntimeError` with the cause; Rust `MaintenancePolicy::failed`,
  `SimError::PolicyFailed`).
- Python dispatchers run in the engine: `sim.run` / `run_log` pass the tool
  groups' rules registered from Python; the engine calls `pick(queue, now)`
  per decision with `QueueEntry` objects (all fields of the Rust
  `QueueEntry`; `entry[0]`, `entry[1]` keep the old `(lot_id, arrival_t)`
  protocol; `needs_next_work = True` fills `next_work_min`). An exception or
  an index out of range stops the run (`RuntimeError`, the error as cause;
  Rust: `Dispatcher::failed`, `SimError::DispatcherFailed`). About 1 us of
  overhead a decision. Example `examples/minifab/dispatcher.py`.
- Workload release (schema 0.25.0): `ReleaseControl.bottleneck_h` and
  `bottleneck` (CLI `--bottleneck-h H`, `--bottleneck GROUP`; Python
  `run(bottleneck_h=, bottleneck=)`): a release waits while the lots in the
  line bring H hours per tool or more of work to the bottleneck that it has
  not started (default bottleneck: highest planned utilization).
  `ReleaseControl.wip_lots` is now optional (one of the two is required).
  `ReleaseHold.mean_lead_time_h`: planned release to ship. On the synthetic
  fabs neither limit shortens the lead time; the workload limit cuts the
  cycle time slightly more than CONWIP at the same output.
- CONWIP release control (schema 0.24.0): `Scenario.release_control`
  (`ReleaseControl.wip_lots` >= 1; CLI `--conwip N`; Python
  `sim.run(... Scenario(release_control=...))`, `run(conwip=)`). Releases
  past the cap wait as orders and go in, oldest first, when a lot ships;
  `lot_release.value` = the wait (only with release control).
  `Kpis.release_hold` (released, held, mean/max hold minutes). Mini fab
  with exponential releases, 60 days: CT 15.0 -> 13.8 h at cap 20, same
  output.
- Dispatcher `winq` (work in next queue): `QueueEntry.next_work_min`
  (filled in only when `Dispatcher::needs_next_work`, a new trait method
  with default `false`), CLI `--dispatch RULE` for every group. In a split
  job shop it cuts the mean cycle time by ~9 %. On the large re-entrant
  synthetic fab FIFO stays best (winq 164.1 h vs 154.7 h; spt and cr far
  worse).
- Look-ahead batching (schema 0.23.0): `Scenario.batch_policy`
  (`max_wait`, the default, or `look_ahead`; CLI `--batch-policy`). With
  `look_ahead`, a batch that is not full starts at once unless waiting for
  the lots due at the group (on their way, in process at the step before,
  or still to be released) takes fewer tool minutes per lot. Mini fab, 60
  days: CT 13.37 -> 12.83 h.
- Layout search: `bay-rows` and `bay-spine` follow their pairwise swaps
  with simulated annealing (4 seeded runs of 4,000 swaps a group; finds the
  optimum of 7 groups in 3 rows, checked against all 5,040 orders), ~10 %
  less flow distance on the large synthetic fab. Their layouts change;
  `bay-grid` and the parity fixtures do not. Row count setting `rows`
  (`wafertwin_layout::Rows`: `fewest`, a number, `best` = least flow
  distance of the counts that fit; registry config `{"rows": ...}`,
  `generate_with`, CLI `--layout-rows`, Python `BayRowsSolver(rows=...)`,
  `BaySpineSolver(rows=...)`); `bay-grid` now rejects settings. Example
  `layout_bench` (wafertwin-cli).
- IFC models (M1): `wafertwin.ingest.ifc.read_ifc` reads tools (building
  element proxies, furnishing and distribution elements typed by
  `ObjectType` or their type object), bays (`BAY...` spaces) and the
  cleanroom from IFC2X3/IFC4/IFC4X3 into a `FloorPlan`; `write_ifc` writes
  a layout as IFC4 (round trip exact). ifcopenshell joins the `cad` extra
  and the dev group; `examples/minifab/floorplan.ifc`, `drawing.py` reads it.
- Stocker cranes (schema 0.22.0): `BayBuffer.cranes` (default 1, CLI
  `--stocker-cranes N`); a lot goes to the stocker with room where the
  cranes' backlog plus the rail minutes to its bay is least (the nearest
  without handling, so runs without `handling_min` are unchanged).
- Stocker capacity and handling (schema 0.21.0): `BayBuffer.stocker_lots`
  (lots a stocker holds, those on their way included; a full one passes the
  lot to the next nearest, all full: to the bay) and `BayBuffer.handling_min`
  (one crane per stocker, first come first served; `store` when put away,
  `retrieve` when handed out). CLI `--stocker-lots N`,
  `--stocker-handling MIN`. Both off by default: bay buffers without them run
  as before.
- Bay buffers (schema 0.20.0): `Scenario.bay_buffer` (`BayBuffer.lots`,
  `lots_per_tool`): a bay holds that many lots (queued, held or on their
  way); a lot whose bay is full waits in the nearest stocker and is fetched
  when a place frees. Event kinds `store` and `retrieve` (value = minutes
  stored), `Kpis.storage`, `SimError::BufferWithoutStocker`,
  `wafertwin_amhs::add_lane_stockers` (Python `amhs.add_lane_stockers`), CLI
  `--bay-buffer K` (K lots per tool, a buffer stocker per AMHS lane). Off by
  default: scenarios without it run as before.
- Spine layouts (schema 0.19.0): `Bay.faces` (`south`, the default, or
  `north`: the front at `y_m + length_m`; `Bay::front_y`), layout solver
  `bay-spine` (`wafertwin_layout::BaySpineSolver`, `SPINE_AISLE_M`, CLI
  `--solver bay-spine`, Python `layout.BaySpineSolver`): rows in pairs
  facing each other across an aisle, ordered by lot flow as in `bay-rows`.
  `wafertwin_amhs::build_spines` (called by `build_loop` when a bay faces
  north): a racetrack per aisle with crossovers at every bay column, trunks
  between spines; `add_stocker` and `add_intrabay` work on it. Layouts
  without north-facing bays are unchanged.
- Layout solver `bay-rows` (`wafertwin_layout::BayRowsSolver`, CLI
  `--solver bay-rows`, Python `layout.generate(..., "bay-rows", flows=...)`):
  bays in as many rows as the cleanroom's width holds, ordered by lot flow
  (pairwise swaps from two starts on the flow-weighted loop distance).
  `SolveContext.flows`, `wafertwin_capacity::group_flows`
  (`capacity.group_flows`), `wafertwin_layout::flow_distance_m`
  (`layout.flow_distance_m`). `build_loop` snakes through several rows of
  bays (one row: as before); `add_stocker` works on it. `wafertwin
  generate --rows R`.
- Ports on the main line (schema 0.18.0): `RailBlocking.ports_on_line`
  (CLI `--ports-on-line`, Python `run(..., ports_on_line=True)`). A vehicle
  loads and unloads standing on the rail (half the handling minute each),
  and the vehicles behind it wait; their waits count in `move_end.value`.
  Off by default: scenarios without it run as before.
- Synthetic fabs: `wafertwin generate` (`wafertwin_ingest::synthetic`,
  Python `ingest.synthetic_fab`) writes a fab spec of any size: nine
  process families split into N tool groups, P routes of L mask layers,
  process times from a seed, a cleanroom sized for the capacity plan. README
  has an AMHS study on the default fab (251 tools, 30 days).
- Rail blocking (schema 0.17.0): `Scenario.rail_blocking`
  (`RailBlocking.spacing_m`, default 2 m) makes vehicles drive edge by edge;
  an edge holds `max(1, floor(length / spacing))` vehicles, others wait in
  order at the end of their edge. `move_end.value` = minutes blocked,
  `Transport.mean_blocked_min`; `SimError::RailDeadlock` (Python
  `RuntimeError`) when vehicles wait for each other in a circle; CLI
  `--rail-blocking M`; `wafertwin_amhs::shortest_path_edges`. Scenarios
  without it run as before.
- AMHS intrabay rails: `wafertwin_amhs::add_intrabay` (Python
  `amhs.add_intrabay`, CLI `--intrabay`, `run(..., intrabay=True)`) adds a
  two-way rail down each bay's aisle and a load port per tool (`port` node
  with `tool_id`); `rail_graph` builds a network from drawn rails and ports
  (snapping, junctions, spurs, connectivity issues). The simulator carries
  lots from the bay's port to a tool's load port before a job (new tool
  state `LOAD`) and back after it; graphs without tool ports run as before.
  The viewer colours `LOAD`. DXF floor plans carry the AMHS on layers `RAIL`,
  `RAIL2`, `PORT`, `STOCKER` (`FloorPlan.amhs`, `write_dxf(amhs=...)`).
- Ingest: floor-plan images (`wafertwin.ingest.floorplan`, extra `image`:
  NumPy, OpenCV). `read_floorplan` finds the cleanroom wall, bay frames and
  tools drawn as filled rectangles in their type's legend colour and returns
  the layout, tool groups and site with a list of drawing issues;
  `render_floorplan` draws a layout to that convention. Example
  `examples/minifab/drawing.py` with `floorplan.png`.
- Ingest: DXF floor plans (`wafertwin.ingest.cad`, extra `cad`: ezdxf).
  `read_dxf` takes tools from block inserts (block name or `blocks` mapping
  = equipment type, block extent = footprint, insert rotation, `ID`
  attribute = tool name), bays from closed polylines on `BAY`, the cleanroom
  from `WALL`, units from `$INSUNITS`; same `FloorPlan` as the image reader
  (`FloorPlan.metres_per_px` is now `metres_per_unit`). `write_dxf` writes a
  layout; example `floorplan.dxf`.
- Ingest: scanned line drawings (`wafertwin.ingest.scan`). `read_scan` nests
  the regions closed outlines enclose (cleanroom, bays, tools), straightens
  a skewed scan, measures to the lines' middle and reads each tool's tag by
  OCR (extra `ocr`: RapidOCR, ONNX Runtime; any callable can stand in),
  falling back to the footprints the outline fits. `parse_tag` undoes OCR
  confusions; `render_scan` draws a layout as a line drawing. Example
  `floorplan_scan.png`, `drawing.py --scan`.
- AMHS line stocker: `wafertwin_amhs::add_stocker` / Python
  `amhs.add_stocker` adds a `stocker` node on the interbay loop (a junction
  on the front rail and a port 2 m off it). With one, the simulator releases
  lots at the stocker and carries them back there before `lot_ship`; CLI
  `--stocker`, `run(..., stocker=True)`; `scene.json` gains `stockers` (only
  when there is one). Graphs without a stocker run as before.
- Viewer: `scene.json` gains `vehicles` (per vehicle, runs
  `[t0, t1, x0, y0, x1, y1, loaded]`) with vehicle contention, and
  `apps/viewer` draws the vehicles above the rail (blue when loaded). The key
  is absent otherwise, so other scenes are byte for byte as before.

## Schema 0.16.0

- Vehicle contention: `Scenario.vehicle_contention` makes every move take
  one of `AmhsGraph.vehicles`; event kind `move_request`, `move_start` /
  `move_end` carry the new `SimEvent.vehicle_id` (`move_start.value` = empty
  run minutes); `Kpis.transport` (moves, waits, empty runs, move time,
  vehicle utilization); `wafertwin run --vehicles N` (Python
  `run(..., vehicles=N)`). Events Parquet gains a `vehicle_id` column.

## Schema 0.15.0

- Sensor realism: `SensorSpec.aging_per_day` (drift since the tool's last
  PM or repair, not a precursor) and `SensorSpec.fault` (`SensorFault`:
  `per_week`, `duration_h`, `kind` stuck | offset, `offset`); readings carry
  `SensorReading.sensor_fault` during a fault (CSV column `sensor_fault`
  only when a sensor has a fault model; Parquet column always). Fault
  intervals come from their own stream per (tool, sensor), so readings
  without faults are unchanged.
- False condition alarms: `ConditionMonitoring.false_alarms_per_week`; a
  false `condition_alarm` has no `value`, comes only while the tool is up,
  and a policy acts on it like on any other.
- `wafertwin_sensors::alarm_stats` (Python `sensors.alarm_stats`): recall,
  median lead and false alarms per week of sensor alarms per equipment type,
  to calibrate `monitoring` from synthetic or real alarms.

## Schema 0.14.0

- Condition-based maintenance (ADR 0007): `EquipmentType.monitoring`
  (`ConditionMonitoring`: `lead_h`, `recall`, `maintenance_h`) raises a
  `condition_alarm` event ahead of detected failures;
  `Scenario.maintenance_policy` names a `MaintenancePolicy` plugin
  (`wafertwin_core::plugins`, registry group `maintenance_policies`;
  built-ins `predictive` and `predictive-now`) that answers it. A
  maintenance (`predictive_maintenance` event, state `PM`) averts the
  failure and renews the tool. Sensors end the precursor drift of an averted
  failure at its maintenance. `GroupKpi.condition_alarms` and
  `predictive_maintenances`. `wafertwin_sim::register` registers dispatchers
  and policies. Without monitoring nothing changes.

## Schema 0.13.0

- Recipe times: `Recipe.time_min` and `Recipe.wafer_time_min`. A step
  naming such a recipe runs `time_min` + `wafer_time_min` x the job's wafers
  in the simulator (with the step's `process_time_offset_min` around it);
  `Step.process_time_min` stays the planning time. The Rust `SimInput` gains
  `recipes`; Python `sim.run` / `run_log` take `recipes=` (the example and
  `wafertwin run` pass the spec's recipes). Untimed recipes change nothing.
- Spec check: `wafertwin_capacity::recipe_time_issues` (Python
  `capacity.recipe_time_issues`) reports steps whose `process_time_min` is
  more than 10 % off their timed recipe's time for a full batch
  (`batch_size_lots` lots of the product's `lot_size`); `wafertwin run` and
  the example print them with the other spec issues. No schema change.

## Schema 0.12.0

- LTL dedication: `Step.dedicated_to` (an earlier step of the same tool
  group). A lot runs the step only on the tool that ran its last pass of that
  step, waiting while it is busy, down or in PM; a lot that skipped it runs on
  any tool. SMT2020 import reads `STEP FOR LTL DEDICATION` into it.

## Schema 0.11.0

- Setup campaigns: `SetupChange.min_runs` (default 1). After that change the
  tool runs at least that many jobs in the new state, taking only lots that
  keep it from the top rank of its queue while any wait there; with none
  waiting it may change early. SMT2020 import reads `MINMAL NUMBER OF RUNS`
  into it.

## Schema 0.10.0

- Critical queue time start control: `QueueTimeLimit.max_lots`. At most that
  many lots are between joining the queue of the window's start step and
  tracking in at its end step; later lots wait in front of the start step's
  queue (before the window opens) and go in by rank, then arrival. Without it
  runs are unchanged.

## Schema 0.9.0

- Random times: `Step.process_time_offset_min` (each job takes a uniform
  time within the mean +/- the offset), `Maintenance.duration_offset_h`
  (likewise for PM durations), `ProductSpec.release_dist` (`constant`, or
  `exponential` intervals of the same mean). Draws come from per-tool streams
  `process` and `pm` and per-product streams `release`; without offsets
  nothing is drawn and runs are unchanged.
- Dispatcher `cqt` (Python `QueueTimeFirst`): lots whose critical queue
  time ends at this step go first, earliest deadline first; FIFO otherwise.
- SMT2020 import: uniform `OFFSET`s of route steps (scaled like the mean for
  wafer-by-wafer steps) and of PM durations, and `exponential` release
  distributions.

## Schema 0.8.0

- Rework: `Step.rework_probability` (< 1) and `Step.rework_to` (this step or
  an earlier one). After the step, a lot goes back with that probability and
  runs the steps from there again; event kind `rework`.
- Critical queue times: `Step.queue_time_limit` (`QueueTimeLimit`: `to_step`,
  a later step, and `max_min`), from track-out of the step to track-in at
  `to_step`. A late track-in adds an event `queue_time_violation` whose
  `value` is the minutes over the limit; the lot is not scrapped or reworked.
  The Rust `QueueEntry` gains `queue_deadline_t`.
- `Route.visits()`; capacity planning loads rework loops by their expected
  runs.
- `Kpis.reworks`, `Kpis.queue_time_violations` and the same per group (where
  the rework was decided, where the late lot tracked in), only when non-zero.
- SMT2020 import reads `REWORK PROBABILITY in %`, `STEP FOR REWORK`, `CQT`,
  `CQTUNITS` and `STEP FOR CRITICAL QUEUE TIME` (given at the window's start
  or end step).

## Schema 0.7.0

- Setups: `Step.setup` (setup state), `Step.setup_min`, `Step.setup_always`,
  and `EquipmentType.setup_changes` (`SetupChange`: sequence-dependent times,
  `from` empty = from any state). A tool in another state goes through state
  `SETUP` before processing; a failure during a setup delays it. Free tools
  in the right state are used first.
- Dispatcher `ls` (least setup) and `QueueEntry.setup_min`.
- `GroupKpi.setup_share`, only for groups whose tools were set up.
- Capacity planning adds the time of setups before every job (`setup_always`).
- SMT2020 import: route `SETUP`, `SETUP TIME` and `WHEN`, the `Setups` sheet,
  and `Setupavoidancerule` groups dispatching with `ls`.
- The Python package needs pydantic >= 2.11 (`SetupChange.from_` is
  serialized by its alias `from`).

## Schema 0.6.0

- `ProductSpec.priority` (default 0) and `ProductSpec.super_hot` (default
  false). Queues are kept in priority order and a dispatcher sees only the
  lots of the highest rank, so priorities apply under every rule. Super hot
  lots outrank all others, skip the batch wait, and hold a free tool at their
  next step while in transit. The Rust `QueueEntry` gains `priority`.
- `Kpis.delivery.products`: cycle time and due-date performance per product
  (lots whose id names one). `kpis.json` without due dates or product ids is
  unchanged.
- SMT2020 import reads `PRIORITY` and `SUPERHOTLOT` of the `Lotrelease` sheet.
- `wafertwin_core::product_of_lot` (moved from wafertwin-sim, which re-exports it).

## Schema 0.5.0

- `EquipmentType.pm`: preventive maintenance plans (`Maintenance`: `every_h`
  and `first_h`, or `every_wafers`, plus `duration_h`). The simulator stops
  the tool (state `PM`) when it would turn idle; KPI availability counts PM
  time as down. Capacity planning takes the lost time or the extra load into
  account.
- `Step.sampling_probability`: that share of lots runs the step, the others
  skip it. Capacity, due dates and dispatching use the expected time
  (`Step.expected_min`), and so does `process.raw_process_time_min`.
- SMT2020 import reads the `PM` sheet and writes sampled steps with their
  full time and `sampling_probability` (before: every lot, time x
  probability).

## Schema 0.4.0

- `ProductSpec.due_flow_factor` (default 3.0): a lot is due at release + this
  x the route's raw process time.
- Dispatchers `spt` (shortest process time), `edd` (earliest due date) and
  `cr` (critical ratio) next to `fifo` and `lifo`. The Rust `QueueEntry` now
  carries release and due times and the step's and remaining process time
  (`#[non_exhaustive]`, build it with `QueueEntry::new`).
- Parquet output (crate wafertwin-parquet): `wafertwin run --format parquet`,
  `EventLog.write_parquet`, `sensors.write_parquet`; `--scene-hours` limits
  `scene.json`.
- `sim.run_log` returns an `EventLog` that keeps the events in the engine;
  analytics, sensors and the viewer accept it.
- Faster at scale: KPIs resolve each tool's group once, sensors skip tools
  without sensors, alarms are merged instead of sorting all events.
- Delivery KPIs: `kpis.json` gains a `delivery` section (lots due, on time,
  late, late and unshipped, on-time share, mean tardiness, max lateness) when
  due dates are given: `wafertwin run` always, Python with
  `analytics.compute(due_allowance_min=sim.due_allowances(products, routes))`.
  Without them `kpis.json` is unchanged.
- SMT2020 workbooks: ingest plugin `smt2020-xlsx`, `wafertwin import`,
  `ingest.read_smt2020`. Fab specs may fix `tool_groups`, which then replace
  the capacity plan (`wafertwin run`).

## Schema 0.3.1

- Project renamed from `fabtwin` to `wafertwin` (ADR 0006): one PyPI
  distribution `wafertwin`, crates `wafertwin-*`, entry-point groups
  `wafertwin.*`, schema key `x-wafertwin-schema-version`.
- Schema `$id`s point to
  `https://younghyeonpark.github.io/wafertwin/schemas/<version>/`, where the
  docs workflow publishes them. No field changes.

## 0.3.0 (unreleased)

- Schema 0.3.0: `Recipe`, `RecipePhase`, `ToolSetting`; `Step.recipe_id`;
  `SensorSpec.tool_offset_std`, `tool_gain_std`, `time_constant_min`;
  `SensorReading.recipe_id`, `phase`, `target`.
- Sensor values follow recipe phases, differ tool to tool, follow each tool's
  setting history and respond with a time constant; alarm limits follow the
  setpoint and wait for settling.
- `sensors.check()` validates step, recipe, sensor and tool references.
- Example: seven recipes, four tool settings, a 6 h high-rate trace.

## 0.2.0

- Schema 0.2.0: reliability fields on `EquipmentType`, `SensorSpec`,
  `SensorReading`, event kinds `failure`, `repair`, `alarm`.
- Tool breakdowns in the simulator (exponential/Weibull, preempt-resume).
- New package `wafertwin-sensors`: designed-in sensors, synthetic readings with
  failure precursors, alarms and remaining-useful-life labels.
- Analytics: availability, failures, mean repair time, alarms per group.
- USD export: sensor prims with unit and limits under each tool.

## 0.1.0

- Canonical schema 0.1.0 and JSON Schemas in `spec/`.
- End-to-end pipeline on a synthetic fab: capacity, bay-grid layout, interbay
  OHT loop, discrete-event simulation, KPIs, USD and web 3D export.
