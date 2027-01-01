# Changelog

## [0.1.0-beta.14](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.13...v0.1.0-beta.14) (2027-01-01)


### ✨ Features

* integrate the local dashboard Overview ([#107](https://github.com/nikazzio/engramma-cli/issues/107)) ([1af5ea2](https://github.com/nikazzio/engramma-cli/commit/1af5ea25165f9977fba88a77dec268909ec25a9c))
* open the dashboard on a compact overview of local findings ([1af5ea2](https://github.com/nikazzio/engramma-cli/commit/1af5ea25165f9977fba88a77dec268909ec25a9c))
* open the dashboard on a compact overview of local findings ([c717be2](https://github.com/nikazzio/engramma-cli/commit/c717be2793394d74cd311e0e641ebaf1e4fcf571))


### 🐛 Bug Fixes

* preserve archive scope and refresh resolved Overview findings ([b49eda6](https://github.com/nikazzio/engramma-cli/commit/b49eda6fc2c149023e67ae7da6fe78311d46da87))
* show archive freshness in Overview and navigate from the new start in tests ([48a6c1a](https://github.com/nikazzio/engramma-cli/commit/48a6c1a6af6f51c7e6d2251f40ababf60c16bd4f))

## [0.1.0-beta.13](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.12...v0.1.0-beta.13) (2026-12-29)


### ✨ Features

* inspect code and archive changes in place and explain sync outcomes ([f518520](https://github.com/nikazzio/engramma-cli/commit/f518520091357e75fbc8a09450bd8d7243b24b93))
* inspect scoped code and archive changes and clarify sync outcomes ([382bfb1](https://github.com/nikazzio/engramma-cli/commit/382bfb1255a40e0aee7a8bda126bbe2882747810))
* isolate repository sync and separate file inspection from archive actions ([d25395b](https://github.com/nikazzio/engramma-cli/commit/d25395bfc92212f6f0423a208bd6f4769adb101e))
* scope dashboard checks and archive reviews and clarify shared sync ([b713094](https://github.com/nikazzio/engramma-cli/commit/b713094a0f3d2088f24491953c72022a742dffef))
* scope dashboard checks and archive reviews and clarify shared sync ([482f7d6](https://github.com/nikazzio/engramma-cli/commit/482f7d6cdf9e5d11f268b15b78bfd08da54e439e))
* show update progress and failing steps in the CLI and app ([c75627e](https://github.com/nikazzio/engramma-cli/commit/c75627e59a3d1cb2f2608e0101633d5ff8bedd1f))
* show update progress and failing steps in the CLI and app ([e05d980](https://github.com/nikazzio/engramma-cli/commit/e05d9805865800e6c5228693df12a5a7f4218f33))


### 🐛 Bug Fixes

* keep archive findings, repository checks and sync feedback in scope ([dbf8b66](https://github.com/nikazzio/engramma-cli/commit/dbf8b6653b447cbf36123b0d30a85c4bc3fe8073))
* keep focus on populated panes, show file ownership and open sync logs read-only ([86c6ed9](https://github.com/nikazzio/engramma-cli/commit/86c6ed9c55962d9cf876ca7bba2fae380be7a51b))
* keep sync actions visible and distinguish shared sync outcomes ([b2d70b8](https://github.com/nikazzio/engramma-cli/commit/b2d70b88bd53e5e99662e382c3c025e8d0b52f72))
* pin archive receives to reviewed commits and refresh only affected checkouts ([3e1f163](https://github.com/nikazzio/engramma-cli/commit/3e1f163692568ca4a5e1a4f9b56bc966e4c184a5))
* validate release checksums before transfer and respect non-interactive updates ([7e75910](https://github.com/nikazzio/engramma-cli/commit/7e75910ba147d28c601e7e0613246ccb66be5edf))
* verify remote state and pending branches before skipping sync approval ([bfdd641](https://github.com/nikazzio/engramma-cli/commit/bfdd6417cf7cf28f0a337aa4eca7a54e448f863d))

## [0.1.0-beta.12](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.11...v0.1.0-beta.12) (2026-12-27)


### ✨ Features

* add a skill that reviews the memories of a workspace ([e086ded](https://github.com/nikazzio/engramma-cli/commit/e086ded91acf2d6760c45b7d48073ad6ef68c14b))
* agents search the archive first, and memories are easier to keep in order ([15737ab](https://github.com/nikazzio/engramma-cli/commit/15737ab8e4d6cdfaf915af8b80ec741ae98dbd10))
* ask once about the finished branches, with the same list in the shell and in the app ([82f525c](https://github.com/nikazzio/engramma-cli/commit/82f525c7b6d3afb96cda1708e2e43f3fa735a394))
* report the memories that their index does not list ([fbc7585](https://github.com/nikazzio/engramma-cli/commit/fbc7585ba16bd50c41676963198d1e6a84124925))
* save every part of the archive with one eng save, also from the app ([5db4b67](https://github.com/nikazzio/engramma-cli/commit/5db4b67e89d810ed606d9ae82727cfd99aca8d9b))
* short syncs, one question for finished branches and a complete save ([0c9a7fd](https://github.com/nikazzio/engramma-cli/commit/0c9a7fdd04f48083e866ac66ec3f086233cfe60b))
* start the plan and the results of a sync from totals, with the details on request ([b8322b7](https://github.com/nikazzio/engramma-cli/commit/b8322b7987551fff5ae801abce54340eb3ba2d79))
* tell every active agent where the archive is and to search it before asking ([ded6e3e](https://github.com/nikazzio/engramma-cli/commit/ded6e3e7bdaef077e6a711b2ddfba115fff5e360))


### 🐛 Bug Fixes

* keep refused parts in sight after a retry and send the commits that were waiting ([3221a01](https://github.com/nikazzio/engramma-cli/commit/3221a0100b826d043d38bd75ae4a0329e0c8dc80))
* keep the outcome of a sync when Ctrl+C answers the finished branches ([54daf23](https://github.com/nikazzio/engramma-cli/commit/54daf23cdba69351a5602d8a7e1903af3a7f9168))
* keep the path of this computer out of an archive linked as the Claude directory ([9e251d6](https://github.com/nikazzio/engramma-cli/commit/9e251d6f67aac503d46b0a49179cdaa7345ae865))
* recognize whole file names and links in the memory index ([982201c](https://github.com/nikazzio/engramma-cli/commit/982201c914b5833818311cc7e27a7a6693147ecc))
* report an interrupted save as interrupted, also when a part was refused ([3fac6ae](https://github.com/nikazzio/engramma-cli/commit/3fac6ae0e1eff72d42891da71b8ce86d70afed6b))
* show every failure of the archive in the short sync, and save the parts that are not refused ([a5c2eb4](https://github.com/nikazzio/engramma-cli/commit/a5c2eb490e84aab28a1b2dda39bde88aadeb409e))
* stop the complete save when Ctrl+C reaches one of its commits ([5c25b25](https://github.com/nikazzio/engramma-cli/commit/5c25b25f720b63cc99c60d3bd1477384cf43a19c))

## [0.1.0-beta.11](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.10...v0.1.0-beta.11) (2026-12-26)


### ⚠ BREAKING CHANGES

* accept only off, check and update for session_start
* sync the shared settings and the workspaces in one run
* approve plans only with --yes
* call the shared settings shared in commands, app and archive

### ✨ Features

* accept only off, check and update for session_start ([3192a83](https://github.com/nikazzio/engramma-cli/commit/3192a831df988e028d4ae49131b80cb1ed1b3a0f))
* add workspaces and repositories and update Engramma from the terminal app ([544eb2d](https://github.com/nikazzio/engramma-cli/commit/544eb2d53b13df323bfa3f5b8c9319892223e598))
* approve plans only with --yes ([cecff81](https://github.com/nikazzio/engramma-cli/commit/cecff819dff458435798aa4d779d856d9cc1511d))
* call the shared settings shared in commands, app and archive ([b361b31](https://github.com/nikazzio/engramma-cli/commit/b361b31fb4e3c1fba4c270bf071908ca6417e3a0))
* choose settings changed on both sides from eng conflicts and the app ([151a30f](https://github.com/nikazzio/engramma-cli/commit/151a30fcb27fbe6e48be8d9f2ed67ab18f51b629))
* complete names from the TOML files of the archive ([f5efa58](https://github.com/nikazzio/engramma-cli/commit/f5efa589c65e419e3463f3d8c01b551abfc1b2db))
* declare the archive format and leave a newer one alone ([16a73f8](https://github.com/nikazzio/engramma-cli/commit/16a73f89e1c115288f9ddb7ecf496b0223b0ef61))
* declare the archive format and leave a newer one alone ([3b2ef5f](https://github.com/nikazzio/engramma-cli/commit/3b2ef5fedd8c32ac97777ac6a700e7184942a24d))
* describe the archive and its workspaces in TOML ([16bb97e](https://github.com/nikazzio/engramma-cli/commit/16bb97e86ca532ae0bd3a349922a13fd264e866e))
* place the shared files beside the workspaces in the terminal app ([faea6a8](https://github.com/nikazzio/engramma-cli/commit/faea6a800d56da047e05c6999f1375121f9b271f))
* share settings through the archive and edit every value in the app ([b749b08](https://github.com/nikazzio/engramma-cli/commit/b749b08684c7d9d2027097f35555d126e491712b))
* sum recent activity and list every command in the terminal app ([c568390](https://github.com/nikazzio/engramma-cli/commit/c568390c84f8d767d214c2c0cfcaec502427dccb))
* sync the shared settings and the workspaces in one run ([991e259](https://github.com/nikazzio/engramma-cli/commit/991e259dcd601151757b6c12594e353287673501))


### 🐛 Bug Fixes

* approve, save and relink exactly what a shared sync covers ([8e93d98](https://github.com/nikazzio/engramma-cli/commit/8e93d982f2e27e292711f811e2bb4b7c57783c74))
* give Ctrl+C to every operation around it and to the questions ([424974a](https://github.com/nikazzio/engramma-cli/commit/424974a43dbbb94d06fa84158493bb870473b55b))
* keep answers after a refused creation and refuse a second update from a replaced program ([93de35a](https://github.com/nikazzio/engramma-cli/commit/93de35a3ffb48bd7bce895bd4b83c9d51c21178f))
* keep hook output and unsafe names out of reports and commands ([f30763d](https://github.com/nikazzio/engramma-cli/commit/f30763da8b06c9469ab50fbbcf8de81057464212))
* keep requirement texts and address credentials out of messages, JSON and logs ([267857d](https://github.com/nikazzio/engramma-cli/commit/267857d79411379fde390576f5c8a261eea1b0da))
* keep the install steps of the archive out of the messages printed with JSON ([db22302](https://github.com/nikazzio/engramma-cli/commit/db223026a51e43eb58533ab33172610dceb5f74a))
* keep the order of the completed targets ([2ce732c](https://github.com/nikazzio/engramma-cli/commit/2ce732ccff8f3d4da5967ca6bddf45cb848a5286))
* keep user text, private steps and failed runs in the TOML settings and the dashboard ([1a95bb4](https://github.com/nikazzio/engramma-cli/commit/1a95bb4c164b14f651d01880e667eb2a98fff65c))
* make check and sync describe the same work ([7152840](https://github.com/nikazzio/engramma-cli/commit/715284043f202a6c16bab95d16ebd5cd036d3b76))
* name the complete sync briefly and drop a hint it already covers ([6136128](https://github.com/nikazzio/engramma-cli/commit/6136128157abbb6dbf3e5702c2746767f7984d6b))
* name the programs check in the dashboard, keep notes in the settings file and suggest an update only for a newer format ([ba565bd](https://github.com/nikazzio/engramma-cli/commit/ba565bd0ed6a6a62c27312feb56939f9bfddcb91))
* never expand names from the archive when completing a command ([f9feb55](https://github.com/nikazzio/engramma-cli/commit/f9feb55c9fbee9535af9e1266abd5550124f5100))
* read an archive without Git on the computer ([1cd5dcc](https://github.com/nikazzio/engramma-cli/commit/1cd5dccfcea7c2c3509645900b93aa5f62ed31b1))
* recommend shared sync for the findings it solves ([4ced050](https://github.com/nikazzio/engramma-cli/commit/4ced05030c5f8c035a46a77de3f2009d0d4b9437))
* remove the partial clone when Ctrl+C stops a setup ([54aedf0](https://github.com/nikazzio/engramma-cli/commit/54aedf0f8093c65788481726df307846db183c3e))
* show the cursor and move it with the arrows while typing a text in the app ([5e5cba8](https://github.com/nikazzio/engramma-cli/commit/5e5cba826c9839c1e102ec634ce177f27191bdd9))
* show the name of a setting without control characters ([5b678f8](https://github.com/nikazzio/engramma-cli/commit/5b678f81b508a433126ef591c13252303f462333))
* stop detach and uninstall when Ctrl+C is pressed ([894dde0](https://github.com/nikazzio/engramma-cli/commit/894dde07d99fbdc8363c1a2eebb2e0894458cff7))
* stop on a newer format as soon as this computer knows of it ([2428139](https://github.com/nikazzio/engramma-cli/commit/242813920b32dd32c3673e3d10c7e8bbd18585c4))
* stop the guided setup at every question when Ctrl+C is pressed ([d3c7b05](https://github.com/nikazzio/engramma-cli/commit/d3c7b05caafb1aba3ec404b23522a0cc590b761b))


### ♻️ Refactoring

* give the areas of a check a type and test that texts never decide the behavior ([d34b934](https://github.com/nikazzio/engramma-cli/commit/d34b934d0a7eb7e1f486d7e826cdd90aff00baf4))
* read every declaration of the archive from its TOML files ([e1003c9](https://github.com/nikazzio/engramma-cli/commit/e1003c9d88ce0f7fa2a9443172ad6356981ffe06))
* split detach by responsibility ([7d8fff2](https://github.com/nikazzio/engramma-cli/commit/7d8fff2180e5ca93e056727bb89a9bc591a9d018))
* split the guided setup by responsibility ([909ed2a](https://github.com/nikazzio/engramma-cli/commit/909ed2ae8dfa6cbb464f6ae2cb7d9e1b34a10489))

## [0.1.0-beta.10](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.9...v0.1.0-beta.10) (2026-12-25)


### ✨ Features

* compare with the remotes in check and confirm the sync plan ([45e3abb](https://github.com/nikazzio/engramma-cli/commit/45e3abbd5114735a3e370522950cc555d61f93d1))
* give every command the same rules and simplify settings ([c158a9e](https://github.com/nikazzio/engramma-cli/commit/c158a9ede83c2153479540ed45ec69aad3dffc36))
* give the app and the CLI the same operations and one screen structure ([7a00479](https://github.com/nikazzio/engramma-cli/commit/7a0047976adaecac44efbe8847767c4effa999f6))
* install programs with sync and simplify check, sync and menus ([3cf3a67](https://github.com/nikazzio/engramma-cli/commit/3cf3a67684c0fa561a901b642caa82dfe548545f))
* install the programs of mise with sync and report them in check ([a468428](https://github.com/nikazzio/engramma-cli/commit/a4684281f1508c4436d5474b5fb65bda6bfd1ba6))
* rebuild the terminal app and align every command ([ed83117](https://github.com/nikazzio/engramma-cli/commit/ed8311769d3c33c8489187e51d82be96913d345a))
* rebuild the terminal app around one tree, archive review and scoped sync ([d3d855b](https://github.com/nikazzio/engramma-cli/commit/d3d855ba146dd4ffd4e736764fa47b6110e8dd1a))
* separate saving from sending and rebuild check results in the terminal app ([52cc945](https://github.com/nikazzio/engramma-cli/commit/52cc9451133b8e2ed18c6aeff8715222c0ae36b9))
* share one report across check, sync results and run history ([851985f](https://github.com/nikazzio/engramma-cli/commit/851985fa875ba916cda41f0727b8191d6b81642e))
* unify terminal workflows and sync reporting ([d42562b](https://github.com/nikazzio/engramma-cli/commit/d42562b7b6f66eb9d827455a500280a6419b0af9))


### 🐛 Bug Fixes

* apply the sync checks to eng repair and report a separate push address ([7c93666](https://github.com/nikazzio/engramma-cli/commit/7c93666c9db534c8784d3a053ae362fb193a5b58))
* ask again in setup when receiving changes the approved plan ([3afa283](https://github.com/nikazzio/engramma-cli/commit/3afa283a61bca974a3570f2db98eb3a6c8f52e2a))
* ask again when the archive changes after the global plan ([0dadf22](https://github.com/nikazzio/engramma-cli/commit/0dadf2201082e19ec9f99b4546e561c16fa74d7d))
* keep CLI output inline and unify terminal app navigation and themes ([a1e9e6c](https://github.com/nikazzio/engramma-cli/commit/a1e9e6c1d16ee8f102d97dcae810e3c87955453c))
* keep settings choices visible in short terminals ([57f7523](https://github.com/nikazzio/engramma-cli/commit/57f7523c545424d7b4fa33b40c104710dedc4102))
* let the agent plugin write without reading the help text ([5c76773](https://github.com/nikazzio/engramma-cli/commit/5c76773aad20743000739e9fcbc2e5289f665267))
* move a global link when its destination changes ([9f9ed76](https://github.com/nikazzio/engramma-cli/commit/9f9ed761a42c51ca9ff7e80f4b19a88fbe199025))
* neutralize control characters in a command to copy ([3b9a079](https://github.com/nikazzio/engramma-cli/commit/3b9a079ee11d6b0977840d511b00d554650aac26))
* offer to copy only commands that run and keep them whole ([3a1a852](https://github.com/nikazzio/engramma-cli/commit/3a1a852e1d9a0ccb74d5d069427f985f138f456e))
* preserve edits made while reviewing conflicting files ([4d2cf3b](https://github.com/nikazzio/engramma-cli/commit/4d2cf3b747c8d44d1aa96a03ba0494fc263e22e4))
* preserve reviewed sync scope and push destination ([070c546](https://github.com/nikazzio/engramma-cli/commit/070c5467f422ab02d010f55a42904e0e0dbd9061))
* protect private diagnostics and distinguish workspaces from system sections ([bbabcdc](https://github.com/nikazzio/engramma-cli/commit/bbabcdcbbf5e50084c37777b0e24ef6ba9c71659))
* report every interrupted global sync and read installed programs safely ([0c90502](https://github.com/nikazzio/engramma-cli/commit/0c90502345d0e92734241b0c13f8b3930252be54))
* start Code Review Graph in Codex without the mise shim ([6728295](https://github.com/nikazzio/engramma-cli/commit/672829575faee0365dfedf05b4052b199388f29e))
* stop every long step of a sync on Ctrl+C and keep its outcome ([637d7ad](https://github.com/nikazzio/engramma-cli/commit/637d7ad1fa41046f7054c7ed8925ba6b48af0779))
* stop program installations at once and trust only the list of mise ([a8066af](https://github.com/nikazzio/engramma-cli/commit/a8066af06354dfbf2daf28b6dfef532efb1162dc))


### ♻️ Refactoring

* give findings a typed status instead of comparing strings ([2b11cc0](https://github.com/nikazzio/engramma-cli/commit/2b11cc06f560c440bddc19713d0227afefb935d8))
* remove unused picker confirmations and separate archive review presentation ([0804df0](https://github.com/nikazzio/engramma-cli/commit/0804df02f604ff7298945624b3aeb2bf27d905e8))
* separate check arguments, inspection, actions and reporting ([4893bc6](https://github.com/nikazzio/engramma-cli/commit/4893bc6867c425bdca3353188d5f3cf37b4ef8ba))
* separate sync phases, checkout work, archive delivery and outcomes ([2fbfc88](https://github.com/nikazzio/engramma-cli/commit/2fbfc88651de31b7349af822f1434545ba17e3db))
* separate workspace batches and completion from the sync coordinator ([fb3ffc2](https://github.com/nikazzio/engramma-cli/commit/fb3ffc2a80a8b4518c5b68566f70bbaf3ab4be69))
* share typed commands between CLI dispatch and offline help ([e19ff0c](https://github.com/nikazzio/engramma-cli/commit/e19ff0cce411e4fa2309a8bbdff9f74179ae4dd2))
* use one list and one confirmation in every interactive menu ([96f7391](https://github.com/nikazzio/engramma-cli/commit/96f73910b5145ae31217f488d7a48bef8b5a1ad6))

## [0.1.0-beta.9](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.8...v0.1.0-beta.9) (2026-12-22)

### Installer changes

* Retire `--migrate-bash` and `--restore-bash` from the installer. Existing Rust installations can update with `eng update`.


### 🐛 Bug Fixes

* expose repository skills to Claude Code and report custom memory paths ([4de8c2e](https://github.com/nikazzio/engramma-cli/commit/4de8c2e489bf7e291d013ca6369d7980173b312e))
* preserve repository settings and reconcile private skill links safely ([0c11dcd](https://github.com/nikazzio/engramma-cli/commit/0c11dcd89b0a3fd31ddea7575428ff884bd8cf52))

## [0.1.0-beta.8](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.7...v0.1.0-beta.8) (2026-12-22)


### ✨ Features

* add an interactive sync preview ([f66e5bb](https://github.com/nikazzio/engramma-cli/commit/f66e5bbb4727a6223eb5b2dc8fed69e7d8676771))
* add browsable check diagnostics and refine terminal output ([1d21c7b](https://github.com/nikazzio/engramma-cli/commit/1d21c7b1721cadfd17fbcac9406fad4711ec169f))
* add check browser breadcrumbs and arrow navigation ([3668b2b](https://github.com/nikazzio/engramma-cli/commit/3668b2b42505a4e4f3ad093efae10fdefa03818f))
* add terminal home, workspace reports, and log history ([ef61dd8](https://github.com/nikazzio/engramma-cli/commit/ef61dd8747fd9975c16fc8ea87c7905783db9355))
* keep check scanning and browsing on one screen ([f38c23c](https://github.com/nikazzio/engramma-cli/commit/f38c23cd46b34415665e34cdeb0938e6c70985e4))
* make diagnostics browsable and refine terminal UX ([1c77731](https://github.com/nikazzio/engramma-cli/commit/1c77731e1499c09e5e1b61cd943b32f3ccd8e0e7))
* show severity and checkout details in check browser ([31f564d](https://github.com/nikazzio/engramma-cli/commit/31f564d34596f97425ee32d52b836614ba5a3f3f))


### 🐛 Bug Fixes

* keep archive send arguments within lint limit ([3ab7bbd](https://github.com/nikazzio/engramma-cli/commit/3ab7bbd4863c509bd9f56e47385e7c03ed7e8cec))
* keep progress within the terminal width ([259084b](https://github.com/nikazzio/engramma-cli/commit/259084b6adcc61f0c252d18cdd46f7896aa2ff54))
* preserve terminal sync and report outcomes ([c3a6c37](https://github.com/nikazzio/engramma-cli/commit/c3a6c37c4f0c8881b34e204cb1562cb7ea71ea44))
* report why the Node version check failed ([8248680](https://github.com/nikazzio/engramma-cli/commit/82486809e54094fa60a4fa2c7e6fa56c95068ca9))
* stop sync safely and clarify CLI feedback ([8a118eb](https://github.com/nikazzio/engramma-cli/commit/8a118eb8d7a2c1f91a61be1477095fb737bc8b77))

## [0.1.0-beta.7](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.6...v0.1.0-beta.7) (2026-12-21)


### ✨ Features

* add cross-workspace search and MCP context tools ([aa9a8f9](https://github.com/nikazzio/engramma-cli/commit/aa9a8f91a737cf48c8d07a8b5573c5d16d0fa8ca))
* add cross-workspace search and MCP context tools ([353e46c](https://github.com/nikazzio/engramma-cli/commit/353e46c5d966ec856a3182dd353583d624aafaf6))
* bring the Rust CLI to current Engramma behavior ([aab23a2](https://github.com/nikazzio/engramma-cli/commit/aab23a24d1495827d0623a759edd1d4539899e22))
* browse project status in the Rust terminal picker ([8975ccb](https://github.com/nikazzio/engramma-cli/commit/8975ccb880307cd36c89874c580bf105b7823ab2))
* context health checks in eng check ([88575f9](https://github.com/nikazzio/engramma-cli/commit/88575f99dc40d594b67aedd3740fcddbaa3d90c3))
* context health checks in eng check ([b9f69bc](https://github.com/nikazzio/engramma-cli/commit/b9f69bc0735c74ccae437858c39ac052a8fd7e55)), closes [#52](https://github.com/nikazzio/engramma-cli/issues/52)
* expand pre-commit secret scanner coverage ([9a40a9b](https://github.com/nikazzio/engramma-cli/commit/9a40a9bcff41ba607121a6d02d65e4fa4c69571d))
* expand pre-commit secret scanner coverage ([d827445](https://github.com/nikazzio/engramma-cli/commit/d827445f3f09fd4be09bd218a3882b921478d251))
* finish the Rust migration and bring the CLI logo to the docs ([942db5e](https://github.com/nikazzio/engramma-cli/commit/942db5e92a58bd3be5083c1cc3e160c28421a355))
* inspect workspace links and local repository work in Rust ([cf5c3f2](https://github.com/nikazzio/engramma-cli/commit/cf5c3f251f0414bea3f32d2e2fb4d0e7f87cd929))
* merge archive settings and refresh them at session start in Rust ([d32ada9](https://github.com/nikazzio/engramma-cli/commit/d32ada903711e85a83f318161d715e9837896a0e))
* migrate Bash packages to Rust with automatic rollback and offline restore ([e85b611](https://github.com/nikazzio/engramma-cli/commit/e85b611b24d51e6b22a21fb15c7742e0f9f6d796))
* one visual style for every command, with the logo for sync ([906d9b7](https://github.com/nikazzio/engramma-cli/commit/906d9b7dafc1162943f63adefc2846bd81d6f285))
* one visual style for every command, with the logo for sync ([68f0b72](https://github.com/nikazzio/engramma-cli/commit/68f0b72bf6be011c7a1a2be9e8c234657f39add0))
* package standalone Engramma executables for Linux ([b4c014a](https://github.com/nikazzio/engramma-cli/commit/b4c014a5c51b1c8f9d176000128a1676cbc2dd7c))
* port archive initialization and workspace editing to Rust ([50ded80](https://github.com/nikazzio/engramma-cli/commit/50ded805d5ec1b1a3aa67a6872f8c06a3a02c1dc))
* port archive preview, review checkpoints, notes and logs to Rust ([2976b1e](https://github.com/nikazzio/engramma-cli/commit/2976b1ee998c77de2f967ada36fdb6629e5492f6))
* port archive status and local project handoff to Rust ([d424f72](https://github.com/nikazzio/engramma-cli/commit/d424f72652a339b6bbf55ac897fa0a16ed56cae3))
* port tool inventory and mise installation to Rust ([693094b](https://github.com/nikazzio/engramma-cli/commit/693094b74ea012f8ac8e2bf2635f29a637d2144b))
* port workstation setup, detach and sync progress to Rust ([031f15d](https://github.com/nikazzio/engramma-cli/commit/031f15de0b7b124b0cc2860fb0d6fbd707ee205d))
* report active agent profiles in the Rust CLI ([f38c431](https://github.com/nikazzio/engramma-cli/commit/f38c43161df8d880c71d7cf45e48deb14e356331))
* report integration status with shared workstation profiles ([67ee68a](https://github.com/nikazzio/engramma-cli/commit/67ee68a7e307707cc8de4526a527c6421909463d))
* resolve conflicting personal files with recoverable backups ([60e147d](https://github.com/nikazzio/engramma-cli/commit/60e147d7d70d70392c560918dea4ba827f0aac5e))
* save and push selected archive changes in Rust ([aad9415](https://github.com/nikazzio/engramma-cli/commit/aad9415060f029931993aed3b3efbd996f9a2204))
* share workspace checks and safe sync and setup writes in Rust ([21a66f0](https://github.com/nikazzio/engramma-cli/commit/21a66f0f0e72038dbde9222162ba5c0c1425ebd0))
* the arrow in messages follows the icons setting ([ccb0a9a](https://github.com/nikazzio/engramma-cli/commit/ccb0a9ad055905ad8e9a132660b674a6fe35f34b))
* validate workspace destinations and checkout origins in Rust ([7e18edb](https://github.com/nikazzio/engramma-cli/commit/7e18edb8dbeb5410574f01977ed1ca5fbac86d3f))
* verify and switch release executables in Rust ([f7fb9ab](https://github.com/nikazzio/engramma-cli/commit/f7fb9ab369fa1b369a35bbf36f852caf298758fd))


### 🐛 Bug Fixes

* align Rust check and sync progress and reports with Bash ([895db27](https://github.com/nikazzio/engramma-cli/commit/895db27d15fae1458eeee7c1bb81a98f835b66c2))
* align workstation setup, sync progress and command reports with Bash ([8a47516](https://github.com/nikazzio/engramma-cli/commit/8a475167c74ab00aa2ac25cc9951cc88a5bcb3fe))
* catch secrets ending in a hyphen, password-only URLs and literal dollar signs ([821cd48](https://github.com/nikazzio/engramma-cli/commit/821cd480aff524185482d1ef4284d9ee6d9f3358))
* context budget counts imported files and tests cover agents without Claude ([68ca790](https://github.com/nikazzio/engramma-cli/commit/68ca790bc2d664231125c0eab9ab492a3d98cfed))
* exchange settings atomically and propagate interrupted archive pushes ([b167d63](https://github.com/nikazzio/engramma-cli/commit/b167d6310b22a46b2c88731e5085c3c2df55b6a8))
* expose workspace rules to Claude and align check and sync reports with Bash ([e558813](https://github.com/nikazzio/engramma-cli/commit/e558813356e068f5a6a25cab04568938b8c2548c))
* flush pending sync details and keep live rows within terminal width ([eca2787](https://github.com/nikazzio/engramma-cli/commit/eca2787514ed2f6362863c123f7b7548889a5332))
* keep live files available during replacement and interrupted sync ([7a336cb](https://github.com/nikazzio/engramma-cli/commit/7a336cba2a9e518eb850e51a38cb42ca84343e25))
* keep redirected headers and command suggestions intact ([e8247b8](https://github.com/nikazzio/engramma-cli/commit/e8247b84b014921ef173e12f0b68ef3960f176b0))
* keep setup exit codes for invalid agent options ([f27d813](https://github.com/nikazzio/engramma-cli/commit/f27d81393d95acafe3198067d0d7abffc4e66e15))
* preserve ignored local files during synchronization ([1231d55](https://github.com/nikazzio/engramma-cli/commit/1231d555a65ac39343ab5608bc7df7c757b03285))
* preserve literal notes and report sync branches, global operations and check details ([65ba770](https://github.com/nikazzio/engramma-cli/commit/65ba770e137d5e11bf6e35d54e36c6a8d8039a67))
* preserve reference behavior in workstation and repository sync ([1e6dd90](https://github.com/nikazzio/engramma-cli/commit/1e6dd90992c9f5ec6268f2c7b5d24b5d8c3f4cb2))
* preserve sync scope and workstation state on update failures ([198d633](https://github.com/nikazzio/engramma-cli/commit/198d633139de60ee0050e021d6c8f85cec51d2a3))
* preserve the output contract of workspace review commands ([ef6c7ed](https://github.com/nikazzio/engramma-cli/commit/ef6c7ed391f4cd4ef57792bbb5313baba946cc4f))
* restore live check cursor handling and identify pruned branches by repository ([2cba659](https://github.com/nikazzio/engramma-cli/commit/2cba659ad4ff96aeb72555ecfdc3009c971bb9e5))
* search and read_context check the real file against the allowlist and bound reads ([b027878](https://github.com/nikazzio/engramma-cli/commit/b0278785308d51aa4bed34f18c6e78008a73e37f))
* show usage errors with the failure icon and the help command under it ([fd56925](https://github.com/nikazzio/engramma-cli/commit/fd56925fbc18918feea5b84c0dec81a4b5d056be))
* show usage errors with the failure icon and the help command under it ([476e395](https://github.com/nikazzio/engramma-cli/commit/476e3959147fc3c1cc426d6ff0d2934a4d1bcca7))
* the personal note imports a team AGENTS.md so Claude Code keeps reading it ([178a935](https://github.com/nikazzio/engramma-cli/commit/178a935bb81b0d9f55062b57cb2296fd4d10ac46))
* validate Linux packages before publishing or installing ([bd1e1d0](https://github.com/nikazzio/engramma-cli/commit/bd1e1d083a17091441322a5b5380f48e7ef66dee))


### ♻️ Refactoring

* share Git operations across the Rust commands ([bb3dace](https://github.com/nikazzio/engramma-cli/commit/bb3dace0bda0900feff68a68807f08e422e1b2d9))

## [0.1.0-beta.6](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.5...v0.1.0-beta.6) (2026-12-18)


### 🐛 Bug Fixes

* keep an editor's save made while a file is published ([e4b0cb8](https://github.com/nikazzio/engramma-cli/commit/e4b0cb85e0d3c3ae3fc1900fb6e946eddb3077f1))
* keep diffs, installer commands and raw diagnostics out of operation logs ([8689efa](https://github.com/nikazzio/engramma-cli/commit/8689efa9e8f56a234b25492828cba64cec39e154))
* omit the longest private value first, show tool output without the live zone, and check the index before the first commit ([7036b5c](https://github.com/nikazzio/engramma-cli/commit/7036b5cc75810e2b753cb5c9be11d4259c4f7975))
* preserve setup choices and check all published releases during installation ([acdfec7](https://github.com/nikazzio/engramma-cli/commit/acdfec70fd6fb5a743a1b609316dde1319760647))
* protect team files and local settings, improve setup and release discovery ([90f83ae](https://github.com/nikazzio/engramma-cli/commit/90f83aed9249a0ab0dd7202c577ee0bf47e43f7d))
* protect team files in the index and HEAD during sync and detach ([ef903e1](https://github.com/nikazzio/engramma-cli/commit/ef903e1a30cd3c488cfa695a9e53f9697cccd411))
* recognize linked Git worktrees in checkout listings ([8281bcd](https://github.com/nikazzio/engramma-cli/commit/8281bcd39f074a03adbee0f985266c0e26599c98))
* respect Codex instruction limits and skip installs on incomplete plugin queries ([98c5477](https://github.com/nikazzio/engramma-cli/commit/98c547763e28b3fbfd5e1bb017bacf6f031a2816))
* stage note and settings updates and recheck originals before replacement ([c18b600](https://github.com/nikazzio/engramma-cli/commit/c18b6009888c7fc7a3e240d279a556247b4a0384))

## [0.1.0-beta.5](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.4...v0.1.0-beta.5) (2026-12-18)


### ✨ Features

* add interactive project handoff and guided terminal menus ([#41](https://github.com/nikazzio/engramma-cli/issues/41)) ([1f323ea](https://github.com/nikazzio/engramma-cli/commit/1f323eae9dfb7625579e94700d054a653d631c52))
* change settings from the command line ([#44](https://github.com/nikazzio/engramma-cli/issues/44)) ([e035bb6](https://github.com/nikazzio/engramma-cli/commit/e035bb662e42fed1ea2ef59639c104dffdba92ce))
* color, density, width, progress, prune, fetch_timeout and default_agents settings ([470cdcf](https://github.com/nikazzio/engramma-cli/commit/470cdcf2b12af46fce15c60968f9117fb23d6d09))
* group the summary by kind, one place per line, and list what the run changed ([#42](https://github.com/nikazzio/engramma-cli/issues/42)) ([c5e568a](https://github.com/nikazzio/engramma-cli/commit/c5e568a2fd4d73b7133e8195af9650d3315c125e))
* guided first setup on a new computer ([c185ff0](https://github.com/nikazzio/engramma-cli/commit/c185ff0fa5c21a3243186716d95cce93f4f1929a))
* manage the Claude Code session-start hook per computer ([dcdd7c2](https://github.com/nikazzio/engramma-cli/commit/dcdd7c2fab7f107899ae4ea660f0e6620d726876))
* manage the Claude Code session-start hook per computer ([11a2d62](https://github.com/nikazzio/engramma-cli/commit/11a2d62e96116adb202a6f0f35317bcc5f03821f))
* settings for colors, output, prune, fetch wait and default agents ([7429325](https://github.com/nikazzio/engramma-cli/commit/742932525d0d53def8435a1804eff76fb1693410))
* setup offers the install command of requires.txt for missing programs and agents ([13c8d44](https://github.com/nikazzio/engramma-cli/commit/13c8d44b9936b6afe60139e6a61a1cb91dc9b6a9))
* the installer offers mise before the guided setup ([49757a5](https://github.com/nikazzio/engramma-cli/commit/49757a55e5335a87cf9f81bfcc4e8f6dc1f06af3))
* the wizard checks Git identity and SSH access before a clone and ends with the next steps ([f3f47e2](https://github.com/nikazzio/engramma-cli/commit/f3f47e2756c4571c9add0f036d5df0316c81fc73))


### 🐛 Bug Fixes

* accept a mise activation that leaves the shell to mise ([66966f8](https://github.com/nikazzio/engramma-cli/commit/66966f82f9f941b992896e115961ed5b7c9aab86))
* default_agents refuses an agent named twice and the wizard proposes it for a new archive ([ab6010f](https://github.com/nikazzio/engramma-cli/commit/ab6010fedc6a4590021c7b3558385e9d9d8feb33))
* never list the main branches of a repo as stale ([b273c82](https://github.com/nikazzio/engramma-cli/commit/b273c8232b46745b57743b3882a7a1ef984633b7)), closes [#27](https://github.com/nikazzio/engramma-cli/issues/27)
* read Codex plugins per declared marketplace, recognise legacy instructions and confirm installs ([ed7d486](https://github.com/nikazzio/engramma-cli/commit/ed7d486245d3ebf609a20a0dc03902d85c4c9a27))
* recognise mise and zoxide activations written with a quoted path ([367a2a9](https://github.com/nikazzio/engramma-cli/commit/367a2a91960990e8c0273cb5f1c95729a425ae59)), closes [#35](https://github.com/nikazzio/engramma-cli/issues/35)
* report the archive state after the sync pushed it ([7911c2f](https://github.com/nikazzio/engramma-cli/commit/7911c2f4828f29f469406b04370097d08477fde3)), closes [#34](https://github.com/nikazzio/engramma-cli/issues/34)
* session hook changes share the merge lock, count only a SessionStart hook, and a hook-only file is restored ([ed3e74c](https://github.com/nikazzio/engramma-cli/commit/ed3e74cb5d1be839df5bd3a3b451aa70dd6e49bd))
* show archive save messages in their own block ([e37d089](https://github.com/nikazzio/engramma-cli/commit/e37d089dffcd0d13ab62e274c700b9629a631463)), closes [#22](https://github.com/nikazzio/engramma-cli/issues/22)
* show the output of an install command as it runs ([0b457ec](https://github.com/nikazzio/engramma-cli/commit/0b457ecd85a7b496e079ae96792e9ae81b935c4e))
* small setup, save and prune message fixes ([#40](https://github.com/nikazzio/engramma-cli/issues/40)) ([ed2d977](https://github.com/nikazzio/engramma-cli/commit/ed2d977b22b34a0acd6cfa0e38d4e9537696b34b))
* sync summary, stale branches and shell activation checks ([dfc78fd](https://github.com/nikazzio/engramma-cli/commit/dfc78fd5a09ea89cd1595e60cee8221175801e79))
* wizard SSH checks skip the preview, cover ssh:// and new hosts, read the archive identity and stop their agent ([64f3ecd](https://github.com/nikazzio/engramma-cli/commit/64f3ecd937394c2a4d0842f62e5ab6e6e9c55c04))

## [0.1.0-beta.4](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.3...v0.1.0-beta.4) (2026-12-09)


### ✨ Features

* choose the active integrations on each computer ([87b08c7](https://github.com/nikazzio/engramma-cli/commit/87b08c70efc7729cbeaca5f9b72e0ce4abbdf946))
* install the latest verified release with curl, setup moves the commands from a copy that no longer exists ([7cc14a1](https://github.com/nikazzio/engramma-cli/commit/7cc14a1077ac94b13ba01d5f3b2eb3244bf42281))
* install with curl, move the commands from a deleted copy ([c8d1731](https://github.com/nikazzio/engramma-cli/commit/c8d1731950def66b05bc5210ea2d025680d06926))
* integrations per computer, files removed from the archive kept as copies ([27935af](https://github.com/nikazzio/engramma-cli/commit/27935af792a4e5e004ed5da7baffca3ac4356040))
* keep a global file removed from the archive as an independent copy, check the zsh completion in fpath ([b2b67b8](https://github.com/nikazzio/engramma-cli/commit/b2b67b8112bfb28f5c15ef974e858cd1cec2cc18))
* setup registers the code-review-graph MCP in Claude Code and Codex ([f95e45b](https://github.com/nikazzio/engramma-cli/commit/f95e45b5dd0612a516a147ad62162df394567cb0))
* the folders allowed to Claude Code stay on each computer, setup allows the archive folder there ([b3c0ebb](https://github.com/nikazzio/engramma-cli/commit/b3c0ebb38e975ee658ed2dcba3cddf85e134ae7e))


### 🐛 Bug Fixes

* integrations off here detach later-marked files and drop hooks named after them, hook checks read the JSON, workspace sync recovers removed files, stricter zsh fpath check ([a50b6a0](https://github.com/nikazzio/engramma-cli/commit/a50b6a0e85ba783a8f3e12856fb3662385cf51e9))
* name Claude Code in the code-review-graph MCP message, isolate its tests from the installed claude ([5585330](https://github.com/nikazzio/engramma-cli/commit/5585330a7a99eabcbd7dd1d3cc300e96bd8f9018))
* tools and checks aware of mise and of integrations off here ([a010e18](https://github.com/nikazzio/engramma-cli/commit/a010e181764c98421121aa7694a43f91395f3934))

## [0.1.0-beta.3](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.2...v0.1.0-beta.3) (2026-12-02)


### ✨ Features

* add eng status for status lines and prompts ([f2282fe](https://github.com/nikazzio/engramma-cli/commit/f2282fed1a1da802d4d93ea4a1d508d5c9d91776))
* list personal repository files in .worktreeinclude for new worktrees ([818cb86](https://github.com/nikazzio/engramma-cli/commit/818cb861d23bf6d0063a1ecdd2cf57704e3dcb05))
* remind of unsent archive changes at the end of a session in the agent plugin ([f806537](https://github.com/nikazzio/engramma-cli/commit/f8065379b1d2c9c1d0b7f4b860f726d7399cb6e3))
* show pending archive changes, carry personal files into worktrees, and remind at session end ([0ccd7f0](https://github.com/nikazzio/engramma-cli/commit/0ccd7f0fca719e1a8c2efa922fc1b0d71787a93f))


### 🐛 Bug Fixes

* keep eng status read-only and protect hand-edited .worktreeinclude files ([a0c8d12](https://github.com/nikazzio/engramma-cli/commit/a0c8d12db97498c0c182657dfa22993f6e96d437))

## [0.1.0-beta.2](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.1...v0.1.0-beta.2) (2026-11-30)


### ✨ Features

* add JSON output to check and list ([714693e](https://github.com/nikazzio/engramma-cli/commit/714693ea5ccb05db63631268a57501d9d72444c5))
* add JSON output to check and list ([ed3d212](https://github.com/nikazzio/engramma-cli/commit/ed3d212e87df8397ff4df7452ca7aebdd46927a9))
* add optional Claude Code and Codex plugins with local MCP tools ([73c833e](https://github.com/nikazzio/engramma-cli/commit/73c833e254b50a682a6eb0ca5a7851020bdaad0c))
* add optional Claude Code and Codex plugins with local MCP tools ([4e99549](https://github.com/nikazzio/engramma-cli/commit/4e995499b3991b3963ce9315fff0fbc5eaede91f))
* add workspace review commands and a chaptered terminal demo ([8892ddd](https://github.com/nikazzio/engramma-cli/commit/8892dddb5109d37c050bd2920c4aebb77bda5d66))
* review and save workspace changes, verify updates, and navigate the terminal demo ([e4adb47](https://github.com/nikazzio/engramma-cli/commit/e4adb472f75c67d8dd04119f5d2057dc0d3a8460))


### 🐛 Bug Fixes

* retain displaced files and run archive hooks from their original paths ([d35e130](https://github.com/nikazzio/engramma-cli/commit/d35e1309c6410ca09970bdcc545e21a95ec638d0))
* show the archive path with ~ in save, new and add ([233c580](https://github.com/nikazzio/engramma-cli/commit/233c580b1289e089235349b03dd7c6852d9de909))
* show the archive path with ~ in save, new and add ([8b766e6](https://github.com/nikazzio/engramma-cli/commit/8b766e6e45cef1a89b52bbab94fe24c2020e4698))
* verify plugin write capabilities and require confirmed sends ([ec82c89](https://github.com/nikazzio/engramma-cli/commit/ec82c8985e6966db7b8d7fe273eb593463283d08))

## 0.1.0-beta.1 (2026-11-29)

First beta. Engramma keeps agent instructions, notes, skills, and Claude Code memory in a private Git archive and links them into your projects on Linux and WSL.

### ✨ Features

#### Setup and agents

* Guided setup: choose a new archive, an existing directory, or a private Git URL, then the agents and Claude memory. A preview comes before any change, and the first workspace can be synced right away. `--agents` and `--non-interactive` cover scripted setups.
* Claude Code, Codex, and GitHub Copilot CLI, chosen per computer with `eng setup --agents`. `eng agents` shows the selection. Copilot CLI receives personal instructions, skills, and repo context.
* The program lives apart from the private archive. The archive is chosen per computer, or per run with `--data-dir`.

#### Sync

* `eng sync <ws>` clones and updates the workspace repositories and links their notes, files, skills, and memory. `--dry-run` previews from local state.
* `eng sync <ws> --repo <directory>` updates a single repository. The archive commit contains only its data.
* `eng setup` and `eng sync global` apply this computer's settings, general skills, and declared plugins.
* `eng save` commits and pushes. The next save retries a failed push.
* Sync checks remotes and contested destinations before updating projects, keeps checkouts with a detached HEAD, and `--prune` keeps branches with local-only commits.

#### Claude Code memory

* Optional memory sync through the archive, with verified capture, backup, and handling of interruptions.
* A per-file inventory in the log tells apart linked, saved, pushed, and to-be-pushed memory. Memory sync can be turned off without losing the memories already linked.

#### Checks and configuration

* `eng`, `eng <ws>`, and `eng global` check without changing anything. `eng check --refresh` verifies the remote. Checks report uncommitted files, stashes, and local-only work.
* `eng config` shows every setting of this computer with its value, origin, and meaning: `threads`, `parallel`, `icons`, `theme`, `workspaces_root`, and `logs_keep`. `eng check` warns about unknown keys and invalid values.
* `eng tools` and `eng tools install` handle programs from mise and `requires.txt`. `eng integrations` reports boost, caveman, code-review-graph, and repomix when listed in the archive.
* `eng detach` turns managed links into independent copies. `eng detach all --uninstall` also removes the untouched files recorded at installation. It keeps local changes, even those written during the removal, can be repeated after a failure, and allows a reinstall from another clone.

#### Safety

* Divergent data is never overwritten. A team file is not replaced by a personal file with the same name, failed copies and backups keep the local file, merged settings conflicts are chosen per key, and an emptied `settings.json` does not empty the archive.
* Settings merges keep separate bases per archive and destination. Paths are saved atomically, each archive has a lock, and backups live in `~/.local/state/engramma/backup/`.

#### Interface and documentation

* English interface with per-command help and distinct exit codes for usage errors. `--plain` prints static output.
* Documentation site and `scripts/demo.sh`, a full sync with fake data in a temporary directory.
