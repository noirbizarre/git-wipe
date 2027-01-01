# Changelog

All notable changes to this project will be documented in this file.

This project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

> **This project was renamed.** It was `git-synchronizer`, providing a
> `git sync` command configured under `[sync]`; it is now `git-wipe`, providing
> `git wipe` configured under `[wipe]`. Entries below the rename refer to the
> old names, and their links resolve through GitHub's repository redirect.
> There is no automatic configuration migration. Back up each Git config file
> containing old settings, then manually move the supported `protected`,
> `ignore`, `remote`, `effort`, `minage` and `jobs` entries from
> `[sync]` to `[wipe]`, preserving repeated entries and their scope. Review any
> existing `[wipe]` entries before combining them. In `[branch "<name>"]`
> sections, rename `sync-protected` to `wipe-protected` and `sync-ignored` to
> `wipe-ignored`. Review other old keys individually rather than copying them
> wholesale; the README's Configuration section lists the current settings, and
> `wipe.deleteWorktree` replaces the removed `worktrunk` entry.
> Run `git wipe config list` to review the result before cleanup.

## [0.12.0](https://github.com/noirbizarre/git-wipe/compare/0.11.0..0.12.0) - 2027-01-01

### 💫 Features

- **cli** Use console-colors to decide when output is colored - ([3b70882](https://github.com/noirbizarre/git-wipe/commit/3b708827e9ad3f413b220ae8952c37bf87e6ebb8))
- **ui** Report fatal errors with miette-console - ([d64a947](https://github.com/noirbizarre/git-wipe/commit/d64a94722906d063ab2a26b845d049ef0e3642d5))

### 🐛 Bug Fixes

- **cli** Wrap the help, use the template colors and remove blank lines - ([ea9661d](https://github.com/noirbizarre/git-wipe/commit/ea9661dbafbe975977a02e885e4be376443afb1d))

### 🏗️ Build

- **deps** Update choisir to 0.7 - ([f0afb65](https://github.com/noirbizarre/git-wipe/commit/f0afb65c030fce8ce2b84db657cc9eb745dec073))
- **deps** Update choisir to 0.6, the locked crates and the mise tools - ([1f6d9f7](https://github.com/noirbizarre/git-wipe/commit/1f6d9f7e71be7b87b7556d69024f3674f9869422))

### Tpl

- Render rust at main - ([e11bb8b](https://github.com/noirbizarre/git-wipe/commit/e11bb8bd49429b977ce1f6288b8cd2d69a81dfc8))

## [0.11.0](https://github.com/noirbizarre/git-wipe/compare/0.10.1..0.11.0) - 2026-12-30

### 🐛 Bug Fixes

- **branch** Keep a branch whose worktree was not removed - ([c5776b1](https://github.com/noirbizarre/git-wipe/commit/c5776b181d48de281a4904e1f4cef9b6874802d7))
- **ci** Check the MSRV with the declared toolchain - ([6085dc6](https://github.com/noirbizarre/git-wipe/commit/6085dc63a25fe4480fafd24fe1005a5f82ff9721))
- **commands** Leave GIT_WIPE_BRANCH unset for orphan worktrees - ([bf2a757](https://github.com/noirbizarre/git-wipe/commit/bf2a75738be5b709c7131d1158782cf4cb1cad04))
- **config** Name the invalid pattern setting and unknown remotes - ([9c0ffc7](https://github.com/noirbizarre/git-wipe/commit/9c0ffc7c92995d99e46ef8e6c414e0e041a9252f))
- **config** Accept wipe.worktrunk without a value - ([f7782cd](https://github.com/noirbizarre/git-wipe/commit/f7782cd2919419fc5d8f781edc665980b727eff7))
- **errors** Show why a hook failed - ([2c2cbb4](https://github.com/noirbizarre/git-wipe/commit/2c2cbb4a203a91e3686689f9c9be9222f0aae4d8))
- **forge** Detect merged stacked pull requests rebased by GitHub ([#158](https://github.com/noirbizarre/git-wipe/issues/158)) - ([e495723](https://github.com/noirbizarre/git-wipe/commit/e49572380fc833dcb8d55d7000e27fa52bdfbb81))
- **git** Report why Git refuses a repository - ([f429bae](https://github.com/noirbizarre/git-wipe/commit/f429bae2d23a791efad93fd03eaa779da8a04811))
- **json** Report deprecated settings as warnings - ([82ad869](https://github.com/noirbizarre/git-wipe/commit/82ad86954d8fea42c9ad7de6ede1c5414284a878))
- **json** Use absolute paths and one-line causes in warnings - ([5efdeac](https://github.com/noirbizarre/git-wipe/commit/5efdeac40bb2da24e86ed5f31f8cfc53adf59618))
- **messages** Name every accepted token and the full key that was set - ([cad8d4b](https://github.com/noirbizarre/git-wipe/commit/cad8d4b8b5b120a6c4b9fc0771875ad7dfa0ce67))
- **remote** Delete a remote branch only at its analyzed commit - ([b4b31d9](https://github.com/noirbizarre/git-wipe/commit/b4b31d901130c7ffba2868e5a42757bcfc6cb1bc))
- **setup** Say when remote deletion stays allowed without remotes - ([b275bf0](https://github.com/noirbizarre/git-wipe/commit/b275bf0f39061cfa059a7c01d6a07cc2296f8086))
- **ui** Color stderr messages according to stderr - ([1aa8358](https://github.com/noirbizarre/git-wipe/commit/1aa8358823231eb3473fdc2985396991a386aee7))
- **worktree** Treat a worktree whose status is unreadable as dirty - ([6417e0a](https://github.com/noirbizarre/git-wipe/commit/6417e0acfb344c90a486f279fd1266ec9e8b7d03))
- **worktree** Explain why a dirty orphan worktree is skipped - ([6988bb2](https://github.com/noirbizarre/git-wipe/commit/6988bb202e2a514941c2ff65a257d52b81e4c5ce))
- **worktree** Never offer the main worktree for removal - ([891b295](https://github.com/noirbizarre/git-wipe/commit/891b2951ffa791d42c110b0cba142c486ce8c3a0))

### 🔨 Refactor

- **config**  🚨 **breaking** Remove the deprecated wipe.worktrunk setting ([#161](https://github.com/noirbizarre/git-wipe/issues/161)) - ([9496955](https://github.com/noirbizarre/git-wipe/commit/94969550158d421d297eba088ed4605e129160c3))

### 📚 Documentation

- **agents** Correct the typed error guidance - ([c927e9f](https://github.com/noirbizarre/git-wipe/commit/c927e9f71a2807bfdad50d8959311c2c27b68fc3))
- **agents** Describe both steps of a template update - ([c16e1f1](https://github.com/noirbizarre/git-wipe/commit/c16e1f17efbfca4b058148e8ff2556f11cfbe72e))
- **cargo** Stop saying that no release archive is uploaded - ([2e5df75](https://github.com/noirbizarre/git-wipe/commit/2e5df7515cb728188043b40d333f21bc12a41386))
- **cli** Complete the help of --delete-gone and status --merged - ([00bbe17](https://github.com/noirbizarre/git-wipe/commit/00bbe17cf34e6775ea36e0f82d3e22fea7cdd32c))
- **comments** Correct comments that describe earlier behavior - ([4059ac1](https://github.com/noirbizarre/git-wipe/commit/4059ac1f4e3556ef08734a374536c345cf34cdd6))
- **json** Document the nested entries and the configuration listing - ([95d775f](https://github.com/noirbizarre/git-wipe/commit/95d775f8edc5718e73db15466ce9931e168df4e6))
- **json** List the outcomes possible after clearing a stale lock - ([56a8db8](https://github.com/noirbizarre/git-wipe/commit/56a8db89fe38030dead62c9ecf6fa0cbe7326abd))
- **mise** Stop describing mise ci as everything CI runs - ([4182887](https://github.com/noirbizarre/git-wipe/commit/418288751d32be76bd0e306df105984ac5b8eeef))
- **readme** Say that an unreadable worktree counts as dirty - ([373a9de](https://github.com/noirbizarre/git-wipe/commit/373a9de8151853aaacdb1cd27464cd2cc21328cb))
- **readme** List every case that sets GIT_WIPE_FORCE - ([684a120](https://github.com/noirbizarre/git-wipe/commit/684a120b7aae1d1cf0f6cd2ae3f3515531c32022))
- **readme** Say that a diverged target branch is reported as an error - ([2c84f37](https://github.com/noirbizarre/git-wipe/commit/2c84f379dcefa0aec9de63ec754112af8b3f6d9f))
- **readme** Say that gh-ship makes the release public - ([c1720c2](https://github.com/noirbizarre/git-wipe/commit/c1720c26bc587068d843081f3f7fdd9b06f40bc5))
- **readme** Describe what mise run cover does - ([59f47ef](https://github.com/noirbizarre/git-wipe/commit/59f47efc465f668cc85b3726236569ecbf1ba7a1))
- **readme** Sort the status examples oldest first - ([283dbe6](https://github.com/noirbizarre/git-wipe/commit/283dbe6e2435fd4d95bda81fe789da2f460d14ef))
- **readme** Align the descriptions of when first-run setup is skipped - ([7d6e1d2](https://github.com/noirbizarre/git-wipe/commit/7d6e1d2bdd0a48db067135effb551fa4bac6d83f))
- **size** Say that wipe.minSize also measures worktrees - ([e7c238d](https://github.com/noirbizarre/git-wipe/commit/e7c238d4b098cf2c6674a8f3b8d44aeb308d5617))

### 🧪 Tests

- Name tests after the behavior they check - ([aaa158b](https://github.com/noirbizarre/git-wipe/commit/aaa158b2f30d1298a3742eaa6f578f3dc38a2a2c))

### Tpl

- Render rust at main - ([ab457b2](https://github.com/noirbizarre/git-wipe/commit/ab457b22049f479f62a903845b65e2abb6863684))

## [0.10.1](https://github.com/noirbizarre/git-wipe/compare/0.10.0..0.10.1) - 2026-12-30

### 🐛 Bug Fixes

- **pull** Accept target branches that only have unpushed commits - ([8a27946](https://github.com/noirbizarre/git-wipe/commit/8a27946e7c0e797d620982b1263d81b825a497ba))
- **pull** Explain why a target branch could not be updated - ([10a0e07](https://github.com/noirbizarre/git-wipe/commit/10a0e0723d0026e2710cd32ee4612c25cde911eb))
- **setup** Run first-run setup when no branch is protected ([#153](https://github.com/noirbizarre/git-wipe/issues/153)) - ([6dd253a](https://github.com/noirbizarre/git-wipe/commit/6dd253afaf66426b1c6a48556ede4d9f38a21f15))
- **ui** Hide the keyboard footer on confirmations and inputs ([#152](https://github.com/noirbizarre/git-wipe/issues/152)) - ([95f2017](https://github.com/noirbizarre/git-wipe/commit/95f2017a76b08d837261bd0de90ac4a0d38a1407))

### 🧪 Tests

- Cover SHA-256 repositories and malformed object IDs ([#155](https://github.com/noirbizarre/git-wipe/issues/155)) - ([bd73dfb](https://github.com/noirbizarre/git-wipe/commit/bd73dfb8088eccdae42925f30cc5b35566f5cfbf))

### 🏗️ Build

- **deps** Bump vhs from 0.12.1 to 2.0.1 - ([691a7f1](https://github.com/noirbizarre/git-wipe/commit/691a7f11760fae21b101ac28c1556e00a36ea06f))
- **deps** Update mise tools - ([bb21364](https://github.com/noirbizarre/git-wipe/commit/bb21364c0dacf3a4dbeb2866deab8483e0affae6))
- **deps** Update cargo dependencies - ([0e3d4aa](https://github.com/noirbizarre/git-wipe/commit/0e3d4aad7bd39c6b26c56ca8e40c51e6a14dad74))
- **deps** Bump choisir from 0.4.0 to 0.5.1 - ([174e109](https://github.com/noirbizarre/git-wipe/commit/174e1099d42ed6023c08c2efabb5aaf3e1ed3a48))
- **deps** Bump the rust-dependencies group with 2 updates ([#150](https://github.com/noirbizarre/git-wipe/issues/150)) - ([b6e9da8](https://github.com/noirbizarre/git-wipe/commit/b6e9da8ddce8345174551d193fb9cc9078850b4a))

### Tpl

- Render rust at main - ([341366a](https://github.com/noirbizarre/git-wipe/commit/341366a9038413177ca3e74dd482a3051bd7b1e1))

## [0.10.0](https://github.com/noirbizarre/git-wipe/compare/0.9.0..0.10.0) - 2026-12-20

### 💫 Features

- **cleaner** Run optional hooks before and after worktree and branch deletion ([#147](https://github.com/noirbizarre/git-wipe/issues/147)) - ([38adfa4](https://github.com/noirbizarre/git-wipe/commit/38adfa4bfcf3ee051d8551e77c2537fb9ac0095b))
- **cleaner**  🚨 **breaking** Replace the worktrunk integration with deletion commands ([#146](https://github.com/noirbizarre/git-wipe/issues/146)) - ([05a4702](https://github.com/noirbizarre/git-wipe/commit/05a4702afa328af7cacd5580a2952da857d0e7fd))
- Support Jujutsu colocated repositories ([#148](https://github.com/noirbizarre/git-wipe/issues/148)) - ([7d4f971](https://github.com/noirbizarre/git-wipe/commit/7d4f97140784d510f8bc229bac18113118d3a15e))

### 🔨 Refactor

- Share the number-and-unit parsing between Size and MinAge - ([6e455e5](https://github.com/noirbizarre/git-wipe/commit/6e455e552accbebbb43c6d75b69434e257132422))
- Remove the unused miette diagnostics - ([a518296](https://github.com/noirbizarre/git-wipe/commit/a51829638af9ffcf153c65dc7fc04fe52d986587))

### 📚 Documentation

- Remove the stale worktrunk reference in git.rs - ([7c6b3f3](https://github.com/noirbizarre/git-wipe/commit/7c6b3f39c955cffa4c7edfaf063fb9348540a1e0))
- Point the changelog migration note to deleteWorktree - ([9bcfb49](https://github.com/noirbizarre/git-wipe/commit/9bcfb494906693ea946feae3427234d822d3328e))
- Correct the completion files and shells in the README - ([133dbd0](https://github.com/noirbizarre/git-wipe/commit/133dbd052db447a3be7fd054689db926dd816870))
- Describe the three AUR packages in CONTRIBUTING - ([76d4255](https://github.com/noirbizarre/git-wipe/commit/76d42550d6de0232e3e53639a982f817d5973f7e))
- List every setting that setup keeps - ([c582962](https://github.com/noirbizarre/git-wipe/commit/c5829622774eb54af6400cc56c2947106d59dd52))
- Drop the redundant prek install step - ([9816575](https://github.com/noirbizarre/git-wipe/commit/9816575f9f0a20a2abac6917d753c3e3cfb6d60e))
- Complete the task inventory in CONTRIBUTING - ([5564350](https://github.com/noirbizarre/git-wipe/commit/5564350efe7da368c496376458df7bc095e81583))
- Use gh ship run in the README release section - ([e58d0ba](https://github.com/noirbizarre/git-wipe/commit/e58d0bae15e97af4fe89946a0fb54e63907e72e6))
- Fill in the AGENTS.md project summary and invariants - ([ac95704](https://github.com/noirbizarre/git-wipe/commit/ac957046740ae4299e195ddcbf1333cc93c7859a))
- Rewrite the AGENTS.md layout to match src/ - ([2fdd06c](https://github.com/noirbizarre/git-wipe/commit/2fdd06c83ff9e93bb78e6893f59449ac4c7f68e7))
- Describe the anyhow and Message error model in AGENTS.md - ([e611700](https://github.com/noirbizarre/git-wipe/commit/e611700416ce03f6a8f64a28e3f5aea4f5e84021))

### 🧪 Tests

- Isolate tests from the developer's git configuration - ([e8503c1](https://github.com/noirbizarre/git-wipe/commit/e8503c1da24bdfff68df42d3c8d3e6be4130d02f))

### 🏗️ Build

- **deps** Update cargo dependencies - ([33c3c70](https://github.com/noirbizarre/git-wipe/commit/33c3c7012a0243994942fce2182710365f8398c0))
- **deps** Update mise tools - ([b3ccd29](https://github.com/noirbizarre/git-wipe/commit/b3ccd29ba1bec57ed956940312a8424bfcdf7304))
- **deps** Bump resvg and usvg tools - ([0bc7ac6](https://github.com/noirbizarre/git-wipe/commit/0bc7ac656163c52f02676df57925dc0aa9a08b6c))
- **deps** Bump choisir from 0.3.0 to 0.4.0 ([#142](https://github.com/noirbizarre/git-wipe/issues/142)) - ([bc83b73](https://github.com/noirbizarre/git-wipe/commit/bc83b7363b01bc92883c330bbdedaab1775f33ce))
- **deps** Bump the rust-dependencies group with 4 updates ([#141](https://github.com/noirbizarre/git-wipe/issues/141)) - ([0f78a67](https://github.com/noirbizarre/git-wipe/commit/0f78a670ababd31432c1df477147dc5408276774))

### 🧹 Chores

- **tpl** Migrate template answers - ([fbe1951](https://github.com/noirbizarre/git-wipe/commit/fbe195172fcefef36fe8e0df3b6ae7f402b06702))

### Tpl

- Render rust at main - ([90cf18b](https://github.com/noirbizarre/git-wipe/commit/90cf18bf23bcc17a14321c617a90741a93889379))

## [0.9.0](https://github.com/noirbizarre/git-wipe/compare/0.8.0..0.9.0) - 2026-11-30

### 💫 Features

- **cleanup** Protect worktrees used by live processes ([#132](https://github.com/noirbizarre/git-wipe/issues/132)) - ([7158ef6](https://github.com/noirbizarre/git-wipe/commit/7158ef6c6b0af22ba3d8c990061802b65bfc4fdf))
- **cleanup** Ignore dependency lock-file churn ([#130](https://github.com/noirbizarre/git-wipe/issues/130)) - ([5c2ee7e](https://github.com/noirbizarre/git-wipe/commit/5c2ee7e40113b66a14687e443972a653f8d66f6d))
- **cleanup** Make remote deletion preferences explicit ([#128](https://github.com/noirbizarre/git-wipe/issues/128)) - ([840e6a0](https://github.com/noirbizarre/git-wipe/commit/840e6a092b47436058800fefc87e6d5dd524db41))
- **cli**  🚨 **breaking** Promote setup and colorize help ([#127](https://github.com/noirbizarre/git-wipe/issues/127)) - ([fbaf4ef](https://github.com/noirbizarre/git-wipe/commit/fbaf4efd60512e632e9f6a42e201256365bccfb1))
- **cli** Colorize command help - ([26a8e11](https://github.com/noirbizarre/git-wipe/commit/26a8e11f4100396bcaa40fc2716bce78cd659507))
- **cli**  🚨 **breaking** Promote setup to a root command - ([cf5a374](https://github.com/noirbizarre/git-wipe/commit/cf5a374fe74a687c04f3ef1042013c1b384ff231))
- **config**  🚨 **breaking** Align configuration commands with Git ([#136](https://github.com/noirbizarre/git-wipe/issues/136)) - ([36b7808](https://github.com/noirbizarre/git-wipe/commit/36b7808bb87e6620dc1d4513df44aa36b3fd5de0))
- **ui** Streamline cleanup prompts ([#126](https://github.com/noirbizarre/git-wipe/issues/126)) - ([41444ca](https://github.com/noirbizarre/git-wipe/commit/41444caf02a6674cd7b0c33bfd019c17213b73cb))
- **ui** Adopt choisir 0.3 native prompts and styling ([#124](https://github.com/noirbizarre/git-wipe/issues/124)) - ([906eec8](https://github.com/noirbizarre/git-wipe/commit/906eec8d08219aab0c59bd39d1db88a48e49c5f9))

### 🐛 Bug Fixes

- **aur** Locate generated artifacts through Cargo metadata ([#131](https://github.com/noirbizarre/git-wipe/issues/131)) - ([0d69c86](https://github.com/noirbizarre/git-wipe/commit/0d69c8683eb8d1aa037f33cde5dd380309fe7504))
- **cleaner** Scope target pulls to eligible upstreams - ([230af33](https://github.com/noirbizarre/git-wipe/commit/230af33162e14362d7e55a089610115d0c4b17b9))
- **cleaner** Delete only analyzed local branch tips - ([0918dd5](https://github.com/noirbizarre/git-wipe/commit/0918dd56d294a78f35de3b03c95d75cabb754983))
- **cli** Skip unused worktree backend validation - ([dd1e7f6](https://github.com/noirbizarre/git-wipe/commit/dd1e7f66d40c64f50c73a98e537a303dd2073501))
- **config** Align Worktrunk setup with effective behavior - ([146d0c2](https://github.com/noirbizarre/git-wipe/commit/146d0c29cde818513be28ed9bc881a34c093737d))
- **config** Allow disabling inherited remote deletion - ([e66c092](https://github.com/noirbizarre/git-wipe/commit/e66c0925c0cee2c5a0b0f5fa115531eaa1afc70c))
- **config** Canonicalize boolean values before writing - ([db64263](https://github.com/noirbizarre/git-wipe/commit/db64263ae031dc6fa8e5fbe922f00d1cddc37bc9))
- **config** Validate branch globs before persisting settings - ([119c84e](https://github.com/noirbizarre/git-wipe/commit/119c84e9090139390883697c38d161a2deadf679))
- **config** Preserve setup inheritance and reject inherited list removals - ([53a4beb](https://github.com/noirbizarre/git-wipe/commit/53a4bebad37a87c3f22e82de0a10aafc25fcaf35))
- **config** Abort setup when the forge prompt is cancelled - ([ee12c8a](https://github.com/noirbizarre/git-wipe/commit/ee12c8af72cc912f44369560b3d8128a820d087c))
- **config** Use lowercase Git setting names ([#135](https://github.com/noirbizarre/git-wipe/issues/135)) - ([ced3815](https://github.com/noirbizarre/git-wipe/commit/ced3815c6be1ebbeb59b672b01b580ec3098fdd6))
- **git** Preserve active-operation branch protections - ([081ebdf](https://github.com/noirbizarre/git-wipe/commit/081ebdfaddce4131836e07d2d9ad52d57129dbd8))
- **git** Parse worktree inventories as native NUL records - ([65f10dd](https://github.com/noirbizarre/git-wipe/commit/65f10dd7a523f1cddedcb37f84584f76427e1f38))
- **git** Discover branches independently of display settings - ([6f3edcb](https://github.com/noirbizarre/git-wipe/commit/6f3edcb71192e9ceb554377ad3288ae462e03e42))
- **process** Recognize escaped lsof working directories - ([c7a9be4](https://github.com/noirbizarre/git-wipe/commit/c7a9be454cf4eb5ce135f582f9419e33df08b8b0))
- **ui** Restore distinct multiselect status colors ([#138](https://github.com/noirbizarre/git-wipe/issues/138)) - ([d5c2a6d](https://github.com/noirbizarre/git-wipe/commit/d5c2a6d5cc61e8e5bd923b584febed31da37da94))
- **ui** Replace quoted values with terminal colors ([#137](https://github.com/noirbizarre/git-wipe/issues/137)) - ([bb05feb](https://github.com/noirbizarre/git-wipe/commit/bb05feb51f9627e1310c4304dba0423fc6f4e92f))
- **worktrees** Retain protection for orphaned branch checkouts - ([985c0d8](https://github.com/noirbizarre/git-wipe/commit/985c0d84599bb92e828f54a5a815dbf96f3a8038))
- **worktrees** Report unreadable root sizes as unknown - ([b220af0](https://github.com/noirbizarre/git-wipe/commit/b220af094653495842a733633dabb31abce74bf7))
- **worktrees** Measure symlink checkout freshness without following targets - ([263aaa4](https://github.com/noirbizarre/git-wipe/commit/263aaa49b4abadef01b7daef1b7f7f2eca952741))
- Harden cleanup safety and configuration consistency ([#140](https://github.com/noirbizarre/git-wipe/issues/140)) - ([d98765a](https://github.com/noirbizarre/git-wipe/commit/d98765abffa29fd37acd3cc7e70f9458d1988a8d))

### 📚 Documentation

- **aur** Remove nonexistent service unit descriptions - ([bd2fbf8](https://github.com/noirbizarre/git-wipe/commit/bd2fbf8aab78c025199a13a34881e5db49d1d632))
- **branches** Clarify gone-upstream selection authorization - ([423e4e3](https://github.com/noirbizarre/git-wipe/commit/423e4e367ebd73999d6e50eaa1027c38f181ccb8))
- **changelog** Provide verified configuration migration guidance - ([753bb25](https://github.com/noirbizarre/git-wipe/commit/753bb2559b7f4caa2a7f99f20d63ee1dc1e8c478))
- **ci** Describe all-target MSRV dependency coverage - ([789c79c](https://github.com/noirbizarre/git-wipe/commit/789c79cc3acdd88acccee38f4a081c91b703ef66))
- **cleaner** Describe selections and required confirmations - ([fbafde8](https://github.com/noirbizarre/git-wipe/commit/fbafde8cefe2648e6db8753bdf5a27731d0210f6))
- **cleaner** Distinguish guard visibility from removal eligibility - ([07ae871](https://github.com/noirbizarre/git-wipe/commit/07ae8717eeb028188024332b0df935322d720336))
- **cli** Clarify verbose stderr logs in JSON mode - ([8180497](https://github.com/noirbizarre/git-wipe/commit/8180497d3afc165aa82204b147ddc5a3cdfeaae7))
- **development** Distinguish changelog and version previews - ([c4cf28d](https://github.com/noirbizarre/git-wipe/commit/c4cf28d9bbeeb2b641b71520e5b4fe6d0d807792))
- **json** Scope fatal error reports to parsed invocations - ([c82c9d9](https://github.com/noirbizarre/git-wipe/commit/c82c9d9c92cbdb79ed4dd0fd49fa51828c1214c3))
- **packaging** Distinguish binary and source checksum metadata - ([8bf3d28](https://github.com/noirbizarre/git-wipe/commit/8bf3d28a58e2b09cac435c5fbd5f5dbd58c0ccaf))
- **readme** Add reproducible interactive cleanup demo ([#139](https://github.com/noirbizarre/git-wipe/issues/139)) - ([dbabc91](https://github.com/noirbizarre/git-wipe/commit/dbabc9139653a5a29518101bc02c05ff94a3a9f1))
- **readme** Streamline prose and cleanup overview ([#133](https://github.com/noirbizarre/git-wipe/issues/133)) - ([f26c2b3](https://github.com/noirbizarre/git-wipe/commit/f26c2b349704ad242924f502f1e391dd2b162851))
- **release** Correct rolling publication trigger comment - ([0fff941](https://github.com/noirbizarre/git-wipe/commit/0fff9410d80a94f97ee973b3962a2652ff544b50))
- **setup** Describe deduplicated forge provider labels - ([12f5686](https://github.com/noirbizarre/git-wipe/commit/12f56869f2685a2f2cd1d3e76c306d7ddff26c8e))

### 🧪 Tests

- **cli** Isolate terminal color checks from CI detection - ([5449c9f](https://github.com/noirbizarre/git-wipe/commit/5449c9f7d8d363d080274a328ebba9892eb424e8))
- **config** Bound boolean round-trip scenarios by setting - ([274288e](https://github.com/noirbizarre/git-wipe/commit/274288eb5bc3b2ff3f781a55c4d255eb652b8004))
- **config** Use portable invalid glob syntax - ([cdcc8c4](https://github.com/noirbizarre/git-wipe/commit/cdcc8c41956227ed9c2b1df24a7e419a89306c18))
- **forge** Prevent port reuse in network failure fixtures ([#134](https://github.com/noirbizarre/git-wipe/issues/134)) - ([1b95a8b](https://github.com/noirbizarre/git-wipe/commit/1b95a8be859633180518fd98fe9cf720c25425e7))
- **git** Cover invalid worktree metadata on APFS - ([fd12c0d](https://github.com/noirbizarre/git-wipe/commit/fd12c0de321d5b08f58a85ce3c7f0139d579af15))
- **process** Restrict Unix path semantics to Unix - ([7b10450](https://github.com/noirbizarre/git-wipe/commit/7b10450b2b8a043df1c4b5dcb32eb091b5710b29))
- **status** Avoid timing-dependent alias row comparison ([#129](https://github.com/noirbizarre/git-wipe/issues/129)) - ([1e1b0d7](https://github.com/noirbizarre/git-wipe/commit/1e1b0d761e5436ed381744d3fd2779acfcae0fc6))

### 🏗️ Build

- **deps** Bump nix from 0.28.0 to 0.32.0 ([#123](https://github.com/noirbizarre/git-wipe/issues/123)) - ([992a289](https://github.com/noirbizarre/git-wipe/commit/992a289b4e769762d3aff104ad942a13dc422475))

## [0.8.0](https://github.com/noirbizarre/git-wipe/compare/0.7.0..0.8.0) - 2026-11-28

### 💫 Features

- **report** Use console-json for terminal JSON rendering ([#119](https://github.com/noirbizarre/git-wipe/issues/119)) - ([7f8ed5d](https://github.com/noirbizarre/git-wipe/commit/7f8ed5d90ec57e48737b0908595e853daacb70c8))
- **ui** Migrate to choisir and streamline terminal interactions ([#122](https://github.com/noirbizarre/git-wipe/issues/122)) - ([ef5dbf9](https://github.com/noirbizarre/git-wipe/commit/ef5dbf9661d5f528109a804e5e9e9865eccba7bb))

### 🐛 Bug Fixes

- **aur** Align packaging files with EditorConfig - ([16b663b](https://github.com/noirbizarre/git-wipe/commit/16b663b9f11615b0074154b739099f138ba24165))

### 🏗️ Build

- **deps** Update all dependencies - ([69e28ba](https://github.com/noirbizarre/git-wipe/commit/69e28bae1cbe2b7051ccc9e4a0057d824f33c3bb))

### 🔧 CI

- **deps** Relock with aligned ShellCheck tool key - ([6fe9678](https://github.com/noirbizarre/git-wipe/commit/6fe96784b132d25cb9a7b305fc852264467961ab))

### 🧹 Chores

- **template** Record wordmark and icon selections - ([050a1ff](https://github.com/noirbizarre/git-wipe/commit/050a1ff4179a11bb333154aa4ce18ace25cace1f))
- **template** Merge latest rust.tpl updates - ([83a94d5](https://github.com/noirbizarre/git-wipe/commit/83a94d58af6465c29f2578c4313abd4baee9fc4f))
- Update template tooling and dependencies ([#121](https://github.com/noirbizarre/git-wipe/issues/121)) - ([eadc03d](https://github.com/noirbizarre/git-wipe/commit/eadc03d5f3753c5ab2e1b24ddba6d29fdfa7f98c))
- Remove unexpected opencode report - ([e2ba518](https://github.com/noirbizarre/git-wipe/commit/e2ba5182ec3096ac082498c6a14bb1c0a9e27edc))

### Tpl

- Render rust at main - ([c286615](https://github.com/noirbizarre/git-wipe/commit/c2866159a11e82ddca917adb05269c19b3923668))
- Render rust at main - ([10ad345](https://github.com/noirbizarre/git-wipe/commit/10ad345a06bbb7982535c37f9442b8837df84b50))

## [0.7.0](https://github.com/noirbizarre/git-wipe/compare/0.6.0..0.7.0) - 2026-11-07

### 💫 Features

- **forge** Treat closed requests as cleanup candidates ([#113](https://github.com/noirbizarre/git-wipe/issues/113)) - ([8339f02](https://github.com/noirbizarre/git-wipe/commit/8339f0276303b2478900407e0980df0249e5fecd))

### 🐛 Bug Fixes

- **forge** Detect merged requests in upstream repositories ([#108](https://github.com/noirbizarre/git-wipe/issues/108)) - ([fed8564](https://github.com/noirbizarre/git-wipe/commit/fed8564b8fade806646619ab356a38432722cd43))
- **packaging** Make the AUR source package build ([#104](https://github.com/noirbizarre/git-wipe/issues/104)) - ([5c7a466](https://github.com/noirbizarre/git-wipe/commit/5c7a4664941430d966cf7aaabc46c0754180d3a1))
- **release** Exclude staged assets from crate packages - ([68a6179](https://github.com/noirbizarre/git-wipe/commit/68a617911945da5516e9e6f6cb92910c95e8f86a))
- Align cleanup safety and reporting contracts ([#114](https://github.com/noirbizarre/git-wipe/issues/114)) - ([32e2c1c](https://github.com/noirbizarre/git-wipe/commit/32e2c1c7eedc22b23586bf2daf9c1bbda2ec66d2))
- Parse Windows process probes without locale assumptions - ([8624119](https://github.com/noirbizarre/git-wipe/commit/8624119b64b507e9003c8734fe17cfe6c3b7838a))
- Protect merge resolutions across patch-based strategies - ([7e1189f](https://github.com/noirbizarre/git-wipe/commit/7e1189faa62a5e5ce050e9a0d7f4d0e634f292e1))
- Preserve command context in fatal JSON reports - ([5353c18](https://github.com/noirbizarre/git-wipe/commit/5353c18cec1514e682829ebff48dd90a2b8213f8))
- Emit JSON responses for configuration mutations - ([e0ef6e4](https://github.com/noirbizarre/git-wipe/commit/e0ef6e408265e2d40e5284b7b8701d053a84b759))
- Preserve configuration scopes when removing values - ([13d72fd](https://github.com/noirbizarre/git-wipe/commit/13d72fda3a2555710ebc83ff39c61fd5dae436ac))
- Report merged and gone status independently - ([53047a9](https://github.com/noirbizarre/git-wipe/commit/53047a96fb5e56467df41111035e3c61f05e26b8))
- Honor per-branch ignores during fetch - ([65bb255](https://github.com/noirbizarre/git-wipe/commit/65bb255b56bcdae8e5e606acb4817180b97a35de))
- Scope gone cleanup to refreshed upstream remotes - ([17f338b](https://github.com/noirbizarre/git-wipe/commit/17f338b878ebae7fed73a296e4406f972c75b627))
- Recognize existing local upstream references - ([9be2b80](https://github.com/noirbizarre/git-wipe/commit/9be2b80b38a9f02eec4a5e6163295b9af15af524))
- Preserve worktree locks when process checks are uncertain - ([f409167](https://github.com/noirbizarre/git-wipe/commit/f4091675003473000fa2c35a9cdc859c7cef8d3b))
- Preserve raw worktree filenames in age checks - ([0d41c4a](https://github.com/noirbizarre/git-wipe/commit/0d41c4a22170906603d27b1d09feebb1285b65c6))
- Isolate metadata writes during repository analysis - ([31f21e9](https://github.com/noirbizarre/git-wipe/commit/31f21e9909f48ae3cc31e79b1503679ca27ae613))
- Keep dry-run setup configuration in memory - ([7f0b07a](https://github.com/noirbizarre/git-wipe/commit/7f0b07a6393f1044fe49c04d34b51d49b07b69fe))
- Restrict stale lock recovery to selected worktrees - ([02b2801](https://github.com/noirbizarre/git-wipe/commit/02b2801ebde10a913ecd01a5e704d7d28b341fbc))
- Preserve unmatched merge resolution changes - ([ff22b52](https://github.com/noirbizarre/git-wipe/commit/ff22b52cfe9a7fb6c95d899ab2c24370ee4390de))
- Protect dirty orphan worktrees from unattended removal - ([55ded6f](https://github.com/noirbizarre/git-wipe/commit/55ded6f327f2da4f0ee5cb9f8e6c68493d59f707))

### 📚 Documentation

- **readme** Fix Mermaid flowchart rendering on GitHub ([#107](https://github.com/noirbizarre/git-wipe/issues/107)) - ([e000079](https://github.com/noirbizarre/git-wipe/commit/e0000792d49a0a030ffb9c6e1e5041182e0084c2))
- Clarify current branch forge query scope - ([8830455](https://github.com/noirbizarre/git-wipe/commit/883045571488fbb6fb83093cdcbc9e6d387833d6))
- Clarify the force removal example - ([47da2bc](https://github.com/noirbizarre/git-wipe/commit/47da2bc90cb12a110cdd1003022fee666e32436f))
- Clarify optional VCS tag prefix handling - ([49b9156](https://github.com/noirbizarre/git-wipe/commit/49b9156ab38bdc0758c7dd36ea2dc854983db439))
- Correct packaging release trigger guidance - ([4a1c124](https://github.com/noirbizarre/git-wipe/commit/4a1c12412a071bc2156f340898ef09bc6bf0fba7))
- Describe current engine module ownership - ([7dd5e4a](https://github.com/noirbizarre/git-wipe/commit/7dd5e4a7adee20e57ebf4e16539d5f9d52083da0))
- Align hook guidance with configured checks - ([2917557](https://github.com/noirbizarre/git-wipe/commit/2917557938614db0ceee0ed653e93b8ce45543cf))
- Correct development task commands - ([00198a7](https://github.com/noirbizarre/git-wipe/commit/00198a7e587f9f3605595880bbd9f1d7d484bd62))
- Clarify force deletion candidate guarantees - ([4f9d78d](https://github.com/noirbizarre/git-wipe/commit/4f9d78d1e7bb2f2d03b7b490645a75bde95f9f4f))

### 🧪 Tests

- Compare canonical worktree paths on Windows - ([10e49f6](https://github.com/noirbizarre/git-wipe/commit/10e49f69b104be65e1b6b9674a2a692bfd13d03b))
- Respect macOS filesystem paths and filename constraints - ([4f68512](https://github.com/noirbizarre/git-wipe/commit/4f685127ce8b2f7813f7dd9e6fdf762600e01477))
- Keep filename regression portable to Windows - ([9c64abd](https://github.com/noirbizarre/git-wipe/commit/9c64abd7fff275a09ee469fabacd24ae6a99aea6))

### 🏗️ Build

- **deps** Bump ureq from 3.5.0 to 3.5.1 in the rust-dependencies group ([#115](https://github.com/noirbizarre/git-wipe/issues/115)) - ([1ed7ce8](https://github.com/noirbizarre/git-wipe/commit/1ed7ce80d09984259ffa5f7050eb2fce08dce32b))
- **deps** Update mise.lock - ([3e6bb96](https://github.com/noirbizarre/git-wipe/commit/3e6bb9605e4d838c2a8a6b31442e377198040419))
- **deps** Bump globset from 0.4.20 to 0.4.21 in the rust-dependencies group ([#111](https://github.com/noirbizarre/git-wipe/issues/111)) - ([4ed8ac0](https://github.com/noirbizarre/git-wipe/commit/4ed8ac024fb9a2b507e93bd44f3ea1c1ec642349))
- **deps** Bump the rust-dependencies group across 1 directory with 2 updates ([#109](https://github.com/noirbizarre/git-wipe/issues/109)) - ([c73e57c](https://github.com/noirbizarre/git-wipe/commit/c73e57c22721df97caa3586b82917dbe2cf53b53))

### 🧹 Chores

- **template** Merge latest rust.tpl updates - ([244b5b4](https://github.com/noirbizarre/git-wipe/commit/244b5b4cdb9834f38d892daeb38ca852b8a9cd37))
- **template** Record release authentication mode - ([5811688](https://github.com/noirbizarre/git-wipe/commit/5811688e89eb16ecbd6b7abcb6da7f97dc49d95b))
- **template** Merge latest rust.tpl updates - ([2fb89a7](https://github.com/noirbizarre/git-wipe/commit/2fb89a744228aaf35802331f3fad515126e295af))

### Tpl

- Render rust at main - ([3da371d](https://github.com/noirbizarre/git-wipe/commit/3da371d16919bf146ed1476c4b08f3772107d76d))
- Render rust at main - ([6550951](https://github.com/noirbizarre/git-wipe/commit/655095188a013cabaf0c11ef8c262ce29758f086))

## [0.6.0](https://github.com/noirbizarre/git-wipe/compare/0.5.0..0.6.0) - 2026-10-22

### 💫 Features

- **config** Pre-fill the setup wizard from the existing configuration ([#97](https://github.com/noirbizarre/git-wipe/issues/97)) - ([fe45450](https://github.com/noirbizarre/git-wipe/commit/fe454502c7a6f917f881a216a79b6ee9b5753075))
- **forge** Use forge PR/MR state as the primary merge detection ([#95](https://github.com/noirbizarre/git-wipe/issues/95)) - ([6975be3](https://github.com/noirbizarre/git-wipe/commit/6975be3405030db06c3198dfdfc0e5c3d98963a3))
- **release** Publish native-layout archives from the template's archive step - ([21c1249](https://github.com/noirbizarre/git-wipe/commit/21c124977fb8b40a2ef0c7f4a26c8a2e8ba7217a))

### 🐛 Bug Fixes

- **branches** Compare remote ancestor merges against remote-tracking targets - ([1c6d82b](https://github.com/noirbizarre/git-wipe/commit/1c6d82b6bca8c6f95f818ef1b651040d9ea085c3))
- **cleaner** Preselect only pr-merged branches with a forge, and trust git without one ([#98](https://github.com/noirbizarre/git-wipe/issues/98)) - ([cd6b29a](https://github.com/noirbizarre/git-wipe/commit/cd6b29a11a242b964928081027de712549a66e19))
- **cleaner** Refuse a non-UTF-8 worktree path for worktrunk instead of mangling it - ([6df5b77](https://github.com/noirbizarre/git-wipe/commit/6df5b77045f31a172e570a0d2effe9591c74807a))
- **cleaner** Keep absolute paths in JSON errors for worktree removal and unlock - ([2ff2663](https://github.com/noirbizarre/git-wipe/commit/2ff266376720d4f1d216b090a393409e49f26ca0))
- **cleaner** Leave the branch of a guarded worktree alone instead of failing to delete it - ([b7f0111](https://github.com/noirbizarre/git-wipe/commit/b7f01112618eb2e6a818a83c504c315506f27750))
- **cli** --local-only and --remote-only are mutually exclusive - ([198b138](https://github.com/noirbizarre/git-wipe/commit/198b1383bcd0ff847f459fea832130b26b5c8cb3))
- **config** Validate config set values and keys, and read worktrunk as a git boolean - ([2a77aa6](https://github.com/noirbizarre/git-wipe/commit/2a77aa654984734202073c206f9f73269aeabba8))
- **config** Keep effort, minage, minsize, jobs and forge when re-running the setup wizard - ([fd90dae](https://github.com/noirbizarre/git-wipe/commit/fd90daed6a634ba1489e7151315d61781bb72173))
- **fetch** Prune stale tracking refs of ignored branches ([#94](https://github.com/noirbizarre/git-wipe/issues/94)) - ([4bae1e5](https://github.com/noirbizarre/git-wipe/commit/4bae1e56c11ef63d3b4f13205bf7006c33e54cd3))
- **git** Only treat a missing key as a successful config unset - ([cebc837](https://github.com/noirbizarre/git-wipe/commit/cebc8377c00e371feebe4e0773b8a94c77f8481e))
- **git** Report a failing first command of a pipe as a GitCommandError and drain its stderr - ([1be252a](https://github.com/noirbizarre/git-wipe/commit/1be252a9066747af63e31e94675ccc2e8efaa264))
- **git** Propagate unexpected merge-tree failures instead of reading them as not merged - ([6fcc0c9](https://github.com/noirbizarre/git-wipe/commit/6fcc0c9ed7fc9098a11bf6d1c2df9b1e94011271))
- **status** Warn about failed dirty and unmerged probes like the cleaner does - ([879b422](https://github.com/noirbizarre/git-wipe/commit/879b422899b680fc934c250853877e45cd6e7de3))

### 🔨 Refactor

- **status** Reorder table columns to branch, path, size, age, status ([#92](https://github.com/noirbizarre/git-wipe/issues/92)) - ([c2a06ca](https://github.com/noirbizarre/git-wipe/commit/c2a06ca74d6a768177d9df9e75102019b20eb0b4))
- Share the config section, worktrunk prompt and stale-gone warning, and render worktree paths consistently - ([8c01dff](https://github.com/noirbizarre/git-wipe/commit/8c01dff269f9a0f288072575c8e70dc48a052f79))

### 📚 Documentation

- **ci** The release workflow cross-compiles nine targets - ([9f19763](https://github.com/noirbizarre/git-wipe/commit/9f1976338cd5de50dc801a8fca181748c16dff94))
- **ci** Only the git-wipe AUR package consumes the source tarball - ([8e18d5e](https://github.com/noirbizarre/git-wipe/commit/8e18d5e7de219998ae04829ce935e08c491e45b2))
- **cli** --forge=<KIND> is for hosts whose name does not give the forge away - ([8553c94](https://github.com/noirbizarre/git-wipe/commit/8553c94043cad21117b76102d0854023910527ac))
- **cli** --json suppresses human-readable output instead of sending it to stderr - ([957fa32](https://github.com/noirbizarre/git-wipe/commit/957fa32522a6cfe96b57be74ce14819fe58d44ea))
- **config** Fix stale Config::default and wizard doc references, and the MinAge display example - ([41900e7](https://github.com/noirbizarre/git-wipe/commit/41900e7a2c4cd5e287e7b30658f206f30591388e))
- **main** Explain why fatal, per-item and forge error wording differ - ([f5ef641](https://github.com/noirbizarre/git-wipe/commit/f5ef6413dae739c71bc3abe857654db02a1212e1))
- **packaging** Drop the duplicated Homebrew section and fix the manual setup summary - ([900e191](https://github.com/noirbizarre/git-wipe/commit/900e191ec0d87f7040ffa4c1b0fe7f22d64bdf96))
- **readme** Wrap lines to the template's 120-column markdown lint - ([16571f3](https://github.com/noirbizarre/git-wipe/commit/16571f374cdfb4ef54b746a293127d5f5f494e8e))
- **readme** The simulated merge strategy needs git 2.38 - ([71ada22](https://github.com/noirbizarre/git-wipe/commit/71ada22cb1ddca8fb9443c6bc3b750d0a8fc7a5e))
- **readme** Document remotes_skipped and the per-phase skipped flags in the JSON schema - ([f4c0880](https://github.com/noirbizarre/git-wipe/commit/f4c0880550babbdd1f00404197d66b64be110c2a))
- **readme** Describe what mise run setup installs and what ship:validate needs - ([db7ebe4](https://github.com/noirbizarre/git-wipe/commit/db7ebe46db6fc0d5129ca1be72b854a212fc98b4))
- **readme** Deleted-upstream detection is also reported by status from on-disk refs - ([2c7b294](https://github.com/noirbizarre/git-wipe/commit/2c7b294976ef8aebd619864ec2511cec2f5149f7))
- **readme** Commit messages are checked by the local commit-msg hook only - ([833ef98](https://github.com/noirbizarre/git-wipe/commit/833ef985ec482dda78d30018f2114ee480ce279e))
- **readme** Mise does not install Rust, rustup is a prerequisite - ([5e267eb](https://github.com/noirbizarre/git-wipe/commit/5e267eb2bae4cd9da5d5530eb12d5538e0857c64))
- Document the GITHUB_ENTERPRISE_TOKEN variable and the accepted wipe.forge spellings - ([dd8efca](https://github.com/noirbizarre/git-wipe/commit/dd8efca0bdbef297f80fc5e328190033e6ffbf6d))
- --min-age measures the last change in a worktree, not its creation - ([0211b3f](https://github.com/noirbizarre/git-wipe/commit/0211b3fe0c4d0a8aa6a2931a91f9a254b8a7b4f5))
- Drop the pointer to a consistency report that does not exist - ([ae6d497](https://github.com/noirbizarre/git-wipe/commit/ae6d4970f77856904f7e0c8c60bfb3aa4a1d9d30))
- Forced removal prompt covers dirty worktrees only - ([5c68202](https://github.com/noirbizarre/git-wipe/commit/5c682027590e9b90a8a04017807d136d4b4e13da))

### 🏗️ Build

- **deps** Bump the rust-dependencies group with 2 updates ([#103](https://github.com/noirbizarre/git-wipe/issues/103)) - ([c9fd5f2](https://github.com/noirbizarre/git-wipe/commit/c9fd5f20fe577cd85d107bb4bc18703ed2828f2c))
- **deps** Bump jdx/mise-action from 4 to 5 in the actions group ([#100](https://github.com/noirbizarre/git-wipe/issues/100)) - ([f93eeae](https://github.com/noirbizarre/git-wipe/commit/f93eeaebcce13ca96f9f0bae14a09f0c11426d15))
- **deps** Bump clap_mangen from 0.2.33 to 0.3.3 ([#102](https://github.com/noirbizarre/git-wipe/issues/102)) - ([c9e980f](https://github.com/noirbizarre/git-wipe/commit/c9e980fff0c63f9471a2758aca1dd464fa745c3f))
- **deps** Bump the rust-dependencies group with 9 updates ([#101](https://github.com/noirbizarre/git-wipe/issues/101)) - ([3cb70ab](https://github.com/noirbizarre/git-wipe/commit/3cb70abd1827d73b0c9f721ad0cb107d25355b5c))
- **mise** Lock the tools the template adds - ([b2e0e25](https://github.com/noirbizarre/git-wipe/commit/b2e0e253d4ff1f3f34c0216f51c1dce9a8db1179))

### 🔧 CI

- **release** Use bare version tags like the template - ([ff5aadd](https://github.com/noirbizarre/git-wipe/commit/ff5aadd721f4d9a97ed724f7dcc9a80555d55a5b))

### 🧹 Chores

- Adopt the rust.tpl template - ([cb50dc2](https://github.com/noirbizarre/git-wipe/commit/cb50dc2177d75d3da4682f5dbf66f8ac28fb6098))

### Tpl

- Render rust at main - ([318ccee](https://github.com/noirbizarre/git-wipe/commit/318cceee6f8fc050ef5fc9c8d6711882b9981030))

## [0.5.0](https://github.com/noirbizarre/git-wipe/compare/0.4.0..0.5.0) - 2026-08-19

### 💫 Features

- **ui** Enable fuzzy filtering on branch/worktree multi-selects ([#84](https://github.com/noirbizarre/git-wipe/issues/84)) - ([69a77fe](https://github.com/noirbizarre/git-wipe/commit/69a77feb13ba7d8fb5264d368417fb37ebb585fa))
- **worktrees** Recover from stale worktree locks instead of skipping forever ([#89](https://github.com/noirbizarre/git-wipe/issues/89)) - ([960202a](https://github.com/noirbizarre/git-wipe/commit/960202ac8be278197f65395b2c391f6085b135d3))
- **worktrees** Report worktree sizes and add a --min-size guard/filter ([#90](https://github.com/noirbizarre/git-wipe/issues/90)) - ([6914f77](https://github.com/noirbizarre/git-wipe/commit/6914f77a2d145f2761c4fa9bc1e587333bf18431))

### 🐛 Bug Fixes

- **worktrees** Treat a reference newer than now as zero age, not unknown - ([34d1596](https://github.com/noirbizarre/git-wipe/commit/34d159689f30dc279acd987a568cf39de20e09f2))
- **worktrees** Base worktree age on the last real change, not the admin dir timestamp ([#85](https://github.com/noirbizarre/git-wipe/issues/85)) - ([a53d7e0](https://github.com/noirbizarre/git-wipe/commit/a53d7e022ebfa6c1512a138980c4abb625ca5f16))

### 📚 Documentation

- **readme** Improve the badges row (strip spaces, add missing links, add titles, add AUR) ([#82](https://github.com/noirbizarre/git-wipe/issues/82)) - ([750e815](https://github.com/noirbizarre/git-wipe/commit/750e815965cc88383bcfd1424cb9d3c5c8962547))

### 🔧 CI

- Don't fail-fast the OS test matrix - ([ac92063](https://github.com/noirbizarre/git-wipe/commit/ac92063c3aa0626608e46a363219adb24478e1be))

## [0.4.0](https://github.com/noirbizarre/git-wipe/compare/0.3.0..0.4.0) - 2026-08-16

### 💫 Features

- **branches** Parallelise per-branch and per-worktree inspection ([#78](https://github.com/noirbizarre/git-wipe/issues/78)) - ([4765c8d](https://github.com/noirbizarre/git-wipe/commit/4765c8d4f4373454c299e6ba4bfb0dbdb96d8a00))
- **status** Add a read-only inventory subcommand (git sync status) ([#79](https://github.com/noirbizarre/git-wipe/issues/79)) - ([8a33d0c](https://github.com/noirbizarre/git-wipe/commit/8a33d0c58e04607a09e1a4ddc974e2d96e34c140))

### 🐛 Bug Fixes

- **ci** Keep the source tarball check from killing its own job ([#74](https://github.com/noirbizarre/git-wipe/issues/74)) - ([f99d2c4](https://github.com/noirbizarre/git-wipe/commit/f99d2c44e153b2901260f1f897b0eb9107adbffa))

### 🔨 Refactor

-  🚨 **breaking** Rename the project to git-wipe ([#80](https://github.com/noirbizarre/git-wipe/issues/80)) - ([5f5bcca](https://github.com/noirbizarre/git-wipe/commit/5f5bccac530829d5a86ee5108f0aae57d91f1ea2))

### 📚 Documentation

- **packaging** Drop the AUR bootstrap that was never needed ([#76](https://github.com/noirbizarre/git-wipe/issues/76)) - ([3c5a0d5](https://github.com/noirbizarre/git-wipe/commit/3c5a0d575e7b5c3706e8788f439e39fcb19a3458))

## [0.3.0](https://github.com/noirbizarre/git-wipe/compare/0.2.0..0.3.0) - 2026-08-15

### 💫 Features

- **artwork** Add the logo, icon and social preview ([#55](https://github.com/noirbizarre/git-wipe/issues/55)) - ([1645f1a](https://github.com/noirbizarre/git-wipe/commit/1645f1a753fbe028fabe2bcfc38302b0b8352d2e))
- **branches** Apply advanced merge detection to remote branches ([#59](https://github.com/noirbizarre/git-wipe/issues/59)) - ([dbeb892](https://github.com/noirbizarre/git-wipe/commit/dbeb892cbf8bdde021295a58b99cdb9271940195))
- **branches** Add effort levels for merge detection ([#58](https://github.com/noirbizarre/git-wipe/issues/58)) - ([77b40cf](https://github.com/noirbizarre/git-wipe/commit/77b40cf4b5dab86798acea495060c32acacf643b))
- **ci** Publish a source tarball and an Intel macOS binary - ([8579497](https://github.com/noirbizarre/git-wipe/commit/85794979dab58e3933d5d919519d42c82f388713))
- **cli**  🚨 **breaking** Decouple --force from --yes for worktree force-removal ([#63](https://github.com/noirbizarre/git-wipe/issues/63)) - ([19aeb31](https://github.com/noirbizarre/git-wipe/commit/19aeb31079f889d1c124955b09b0dce976e072c4))
- **cli** Add --json machine-readable output ([#57](https://github.com/noirbizarre/git-wipe/issues/57)) - ([e351e4a](https://github.com/noirbizarre/git-wipe/commit/e351e4ae477f6a8df22e5d7d0deb18a738275867))
- **docs** Generate and ship man pages and shell completions ([#60](https://github.com/noirbizarre/git-wipe/issues/60)) - ([a95efc4](https://github.com/noirbizarre/git-wipe/commit/a95efc46f5546724c6300acaa78e2f92b13ee33a))
- **packaging** Publish a Homebrew formula - ([bae2296](https://github.com/noirbizarre/git-wipe/commit/bae2296ee7d9c5d353d980e0d406caf87e15912b))
- **packaging** Publish on the AUR - ([953316b](https://github.com/noirbizarre/git-wipe/commit/953316b58d7f8937e64ca35619ccdd53c3725614))
- **worktrees** Add a min-age guard for worktree removal (`--min-age`) ([#62](https://github.com/noirbizarre/git-wipe/issues/62)) - ([ffb7c24](https://github.com/noirbizarre/git-wipe/commit/ffb7c24973b2784c797dd16d0b8ce1de8984242b))

### 📚 Documentation

- **readme** Defer the CLI reference to --help and man pages ([#64](https://github.com/noirbizarre/git-wipe/issues/64)) - ([5cfe1e7](https://github.com/noirbizarre/git-wipe/commit/5cfe1e73cbdcd3a4bc894e14010b6312a434bda4))

## [0.2.0](https://github.com/noirbizarre/git-wipe/compare/0.1.1..0.2.0) - 2026-08-15

### 💫 Features

- **branches** Ignore branches matching configured patterns ([#53](https://github.com/noirbizarre/git-wipe/issues/53)) - ([2bf4fbc](https://github.com/noirbizarre/git-wipe/commit/2bf4fbce1b027cdd0fba197992e2929be318742d))
- **branches** Detect branches whose upstream was deleted - ([8a0b3d1](https://github.com/noirbizarre/git-wipe/commit/8a0b3d1a509d68cd193893cdc239fa9afc68843b))
- **branches** Detect squash-merged branches via combined patch-id ([#43](https://github.com/noirbizarre/git-wipe/issues/43)) - ([a83bc0a](https://github.com/noirbizarre/git-wipe/commit/a83bc0ad2ab5f9b3898a27609edf631c3888cecf))
- **branches** Detect branches whose simulated merge adds nothing ([#41](https://github.com/noirbizarre/git-wipe/issues/41)) - ([ce92247](https://github.com/noirbizarre/git-wipe/commit/ce92247b47a267665771661c2862fa164e32a20a))
- **branches** Add patch-id match for merged branch detection ([#40](https://github.com/noirbizarre/git-wipe/issues/40)) - ([725fdfa](https://github.com/noirbizarre/git-wipe/commit/725fdfaf65800eab68621869e5fcc66759604909))
- **branches** Add tree SHA comparison for merged branch detection ([#21](https://github.com/noirbizarre/git-wipe/issues/21)) - ([3e9b570](https://github.com/noirbizarre/git-wipe/commit/3e9b570ef16b6e00b771dafb293720abcdf728fa))
- **branches** Add empty diff detection for squash-merged branches ([#20](https://github.com/noirbizarre/git-wipe/issues/20)) - ([454ee95](https://github.com/noirbizarre/git-wipe/commit/454ee95f77bf6eeabbf20639a8572fac1f8c5164))
- **cleaner** Fast-forward target branches before merge detection ([#23](https://github.com/noirbizarre/git-wipe/issues/23)) - ([8dd9386](https://github.com/noirbizarre/git-wipe/commit/8dd9386cc00d3bec0ed9f41416b3be55c00f1283))
- **ui** Show spinners during slow operations ([#48](https://github.com/noirbizarre/git-wipe/issues/48)) - ([b15df03](https://github.com/noirbizarre/git-wipe/commit/b15df038676125763c65e8c9a2dba9171ace41d4))
- **ui** Add reverse-selection shortcut to multi-select prompts ([#47](https://github.com/noirbizarre/git-wipe/issues/47)) - ([ec50ef5](https://github.com/noirbizarre/git-wipe/commit/ec50ef5ddc0e5cb18892896f0528cfc2c61e47f4))
- **worktrees** Skip locked worktrees during cleanup ([#22](https://github.com/noirbizarre/git-wipe/issues/22)) - ([32f7ab0](https://github.com/noirbizarre/git-wipe/commit/32f7ab011f381d6efc5f47f59754ec3a71f0f921))
- Add worktree force-removal prompts with dirty/unmerged detection ([#39](https://github.com/noirbizarre/git-wipe/issues/39)) - ([7353707](https://github.com/noirbizarre/git-wipe/commit/73537073dc1fbec50aa60b367fef8661522420ed))

### 🐛 Bug Fixes

- **changelog** Remove duplicate header - ([7fccf54](https://github.com/noirbizarre/git-wipe/commit/7fccf54d9c414767eec97d222175bee738626d19))
- **ci** Move codecov status config under coverage top-level key ([#35](https://github.com/noirbizarre/git-wipe/issues/35)) - ([f98ecc0](https://github.com/noirbizarre/git-wipe/commit/f98ecc0081c7d68aae811495a5f7499a68d79f55))
- **ci** Use GitHub App token for release-plz to fix PR recreation ([#16](https://github.com/noirbizarre/git-wipe/issues/16)) - ([0bce1f8](https://github.com/noirbizarre/git-wipe/commit/0bce1f831f0a4708c05e94a4746cd83d5a465ffa))
- **cleaner** Honour --dry-run when worktrunk handled the worktree - ([fe93761](https://github.com/noirbizarre/git-wipe/commit/fe93761ea19d389a6fc7a767a0773c3155248e54))
- **cleaner** Delete branches worktrunk leaves behind on worktree removal ([#46](https://github.com/noirbizarre/git-wipe/issues/46)) - ([2f46528](https://github.com/noirbizarre/git-wipe/commit/2f465285cff5377582fb536ea28f37c0dbe73802))
- **cleaner** Skip force-removal prompt for merged-but-unreachable branches ([#44](https://github.com/noirbizarre/git-wipe/issues/44)) - ([79c3d50](https://github.com/noirbizarre/git-wipe/commit/79c3d50e855d7df060125f39b3beba0a43682b4b))
- **cli** Show clean error when run outside a git repository ([#36](https://github.com/noirbizarre/git-wipe/issues/36)) - ([aeb8fba](https://github.com/noirbizarre/git-wipe/commit/aeb8fbae8e9186bf41e66490c2147621486d4d8e))
- **errors** Stop swallowing git failures as empty results - ([c912daf](https://github.com/noirbizarre/git-wipe/commit/c912daf5d7964493c8057033ed63d0afcd3bc3b0))
- **git** Compare against the merge base in empty-diff detection - ([0c2c663](https://github.com/noirbizarre/git-wipe/commit/0c2c66305fc7d8fe3624d048358009f415e8727c))
- **git** Handle network failures gracefully ([#42](https://github.com/noirbizarre/git-wipe/issues/42)) - ([3587d93](https://github.com/noirbizarre/git-wipe/commit/3587d93dd9929a3b54a5fc2423bbe8a5f55cc02b))
- **ui** Correct summary() pluralization to avoid 'worktreees' - ([4c4c8f0](https://github.com/noirbizarre/git-wipe/commit/4c4c8f0253e37cb30cecb143e48bdad90882d1d4))
- Correct worktrunk detection, config set and a bogus test - ([331cc41](https://github.com/noirbizarre/git-wipe/commit/331cc41f618a0cc929758d6bc1bc08d6c7a0095a))

### ⚡ Performance

- **branches** Use HashSet for O(1) candidate membership checks - ([e7894fc](https://github.com/noirbizarre/git-wipe/commit/e7894fcb51b5e6c84cf38ec424661240eaec1f42))

### 🔨 Refactor

- **cleaner** Simplify deleted-upstream messaging - ([ad896b1](https://github.com/noirbizarre/git-wipe/commit/ad896b19602ca43cbe6c047d0c4f4f30222a8fcd))
- **cleaner** Unify branch and worktree deletion into a single multiselect ([#37](https://github.com/noirbizarre/git-wipe/issues/37)) - ([05b7f5d](https://github.com/noirbizarre/git-wipe/commit/05b7f5d719541884895da96b9a48f930876e568e))
- **cleaner** Add Debug, Clone, Default derives to CleanerOptions - ([513bb52](https://github.com/noirbizarre/git-wipe/commit/513bb523d7273458f6924d4ca3897f4871acafac))
- **config** Extract config_remove_value onto Git - ([d2135bf](https://github.com/noirbizarre/git-wipe/commit/d2135bf3d60c61812e21be2d3342e95dbedc5bff))
- **config** Use SECTION constant instead of hardcoded 'sync.' strings - ([0ad468b](https://github.com/noirbizarre/git-wipe/commit/0ad468b26e119d89fd96298860dadfc8241253f9))
- **errors** Unify git error classification and reporting - ([6f67e2e](https://github.com/noirbizarre/git-wipe/commit/6f67e2e1693078bf05a06481aaf4c21c2807e18c))
- **git** Merge the two worktrunk removal methods - ([b1cc419](https://github.com/noirbizarre/git-wipe/commit/b1cc419235833496fb7bfd0a7abd6bccae8fb4d3))
- **git** Use a single working-directory mechanism - ([37ec64a](https://github.com/noirbizarre/git-wipe/commit/37ec64af33ff9fae05e1dfa0f9228e44e0866be1))
- **git** Route every git invocation through the shared run helper - ([5d8aa71](https://github.com/noirbizarre/git-wipe/commit/5d8aa71badbdae20e50e905fd628f256bad80ae2))
- **tests** Extract shared test helpers into test_helpers module - ([e99f0a5](https://github.com/noirbizarre/git-wipe/commit/e99f0a5e40490d242646e8576fbba2f5daa82715))
- **tests** Standardize test return types to Result<()> - ([c5c2afb](https://github.com/noirbizarre/git-wipe/commit/c5c2afbcbed18e804436a4e109db6f0062acf8f5))
- **ui** Render config output through the Ui abstraction - ([0f50e12](https://github.com/noirbizarre/git-wipe/commit/0f50e123782d67e56d91b13f266cd938281cd9e6))
- **ui** Rename Ui fields to avoid shadowing method names - ([40c8653](https://github.com/noirbizarre/git-wipe/commit/40c8653c2f9b5e094a11dcdd31b2006250ae2ae7))
- **worktrees** Integrate worktree selection into branch multiselect ([#32](https://github.com/noirbizarre/git-wipe/issues/32)) - ([9da4a1c](https://github.com/noirbizarre/git-wipe/commit/9da4a1c11548920f4b8a698df68d01cec455a2e0))
- Use Path types and consistent derives across peer APIs - ([4ba8639](https://github.com/noirbizarre/git-wipe/commit/4ba8639ea6a07aff08bc0dd1f05f13e9300900f4))

### 📚 Documentation

- **changelog** Exclude ci, test, style and merge commits ([#10](https://github.com/noirbizarre/git-wipe/issues/10)) - ([12d7c86](https://github.com/noirbizarre/git-wipe/commit/12d7c86329d4801f161a14f6d9e1b61145e51740))
- **readme** Correct merge-detection diagram, refspec and worktrunk notes - ([dda94db](https://github.com/noirbizarre/git-wipe/commit/dda94dbaa68bedb2a07b44910d57534975ed869a))
- **readme** Describe the dirty-worktree confirmation pass - ([95b3d93](https://github.com/noirbizarre/git-wipe/commit/95b3d930a7b306eed4b9fedc1888caf299897713))
- **readme** Document prek hook installation in the dev workflow - ([ed15f09](https://github.com/noirbizarre/git-wipe/commit/ed15f09fe80bbc33dd6a942853f06a03a0d8a0ba))
- **readme** Correct the fetch step command and scope - ([f95d215](https://github.com/noirbizarre/git-wipe/commit/f95d21538a0d4e2bddcee097cdede75985b0b4c0))
- **readme** Document the full merge detection stack - ([fc0c576](https://github.com/noirbizarre/git-wipe/commit/fc0c576b1d42249cc10ad916594b7ed0eb6682de))
- **readme** List all four well-known protected branch names - ([bb4969d](https://github.com/noirbizarre/git-wipe/commit/bb4969d7ae5cf25e171c38fc07c80103606f700b))
- **readme** Clarify that fetch always targets all remotes - ([c067300](https://github.com/noirbizarre/git-wipe/commit/c067300ca30f3e33f2ded8dd113b2473dbca8d5a))
- **readme** Document the config set subcommand - ([4ac1bba](https://github.com/noirbizarre/git-wipe/commit/4ac1bba6b11398257052f733724c318e83b49266))
- **readme** Fix branch deletion flag from -d to -D - ([0a83097](https://github.com/noirbizarre/git-wipe/commit/0a8309798bf44a38779f2507ba00a5d614d4daf7))
- **rustdoc** Correct docs contradicting their implementations - ([9694c8a](https://github.com/noirbizarre/git-wipe/commit/9694c8a13e95854d1a0f0efaa8cef96b67e51cd7))
- **ui** Document why output methods discard I/O errors - ([1e483b2](https://github.com/noirbizarre/git-wipe/commit/1e483b23725347b03caaf59fffd76d05290cf327))

### 🧪 Tests

- **branches** Pin remote detection to ancestor merges - ([533bfae](https://github.com/noirbizarre/git-wipe/commit/533bfae3999cdd9191030e4eb4470c993f8e72a1))
- Drop the redundant test_ prefix from unit test names - ([0a379da](https://github.com/noirbizarre/git-wipe/commit/0a379daf760a3272153ed6e275a8a164e981beeb))
- Consolidate repository fixtures into test_helpers - ([980218d](https://github.com/noirbizarre/git-wipe/commit/980218d824be8c5d83f164795915fb69a9aefcb9))

### 🎨 Style

- **cleaner** Renumber workflow phase comments to match README - ([170d31b](https://github.com/noirbizarre/git-wipe/commit/170d31b4713dae8655389b89b77169f42ce35e7e))
- **ui** Add colored prefixes and per-fragment styling to output methods ([#34](https://github.com/noirbizarre/git-wipe/issues/34)) - ([09bde99](https://github.com/noirbizarre/git-wipe/commit/09bde99afd49f2deb70533b6e15b52651b408256))
- Unify imports, visibility, naming and doc coverage - ([cc8df59](https://github.com/noirbizarre/git-wipe/commit/cc8df595d04f9c4cb5d669367ef3651244af4334))

### 🏗️ Build

- **lint** Align mise lint task with the enforced clippy scope - ([fe06fd7](https://github.com/noirbizarre/git-wipe/commit/fe06fd783d45e8c51f1cb2e93ac1473a67d85379))

### 🔧 CI

- **codecov** Get Codecov under control ([#33](https://github.com/noirbizarre/git-wipe/issues/33)) - ([17e6e57](https://github.com/noirbizarre/git-wipe/commit/17e6e576f7d9f395780acbbbad907eeb84c691b4))
- **mise** Remove the debug path prefix ([#45](https://github.com/noirbizarre/git-wipe/issues/45)) - ([5cc6bff](https://github.com/noirbizarre/git-wipe/commit/5cc6bff6183848fede3ab3849f81078de4a1c9b5))
- **release** Fix release commit rule ([#19](https://github.com/noirbizarre/git-wipe/issues/19)) - ([67421dd](https://github.com/noirbizarre/git-wipe/commit/67421dda2904c95f204d84b2fa265879e9219fce))
- **release** Enable release for first trial - ([bfd5f1c](https://github.com/noirbizarre/git-wipe/commit/bfd5f1c62efcab3882cd7e3d6b7423b5a02123e2))
- Release with gh-ship and git-cliff instead of release-plz ([#50](https://github.com/noirbizarre/git-wipe/issues/50)) - ([8e73537](https://github.com/noirbizarre/git-wipe/commit/8e73537f47f7b4add45a08c1c677c530079ac5e4))
- Force the worktrunk install so coverage stays deterministic - ([f9722bd](https://github.com/noirbizarre/git-wipe/commit/f9722bd7babc331eadb43c86f65e72b5a20de52a))
- Rewrite release-binaries workflow based on release-plz model ([#12](https://github.com/noirbizarre/git-wipe/issues/12)) - ([366fac8](https://github.com/noirbizarre/git-wipe/commit/366fac8289a9b91a5626cc75ecd2c9c71f77ee29))
- Replace check job with lint using prek-action v2 ([#8](https://github.com/noirbizarre/git-wipe/issues/8)) - ([28d5f1b](https://github.com/noirbizarre/git-wipe/commit/28d5f1bac7e3a6b80079a8f16a13eaa1e42914ec))
- Merge coverage into test job ([#6](https://github.com/noirbizarre/git-wipe/issues/6)) - ([115505b](https://github.com/noirbizarre/git-wipe/commit/115505bbee21cc49078fd11fcba0b081642a318b))

### 🧹 Chores

- **mise** Remove unused git-cliff dependency - ([e431570](https://github.com/noirbizarre/git-wipe/commit/e431570d59823e39cea8479374ac5b5248448c42))

## [0.1.1](https://github.com/noirbizarre/git-wipe/compare/0.1.0..0.1.1) - 2026-04-09

### 🔧 CI

- Release and CI improvements - ([c41c73d](https://github.com/noirbizarre/git-wipe/commit/c41c73d2f970c00fd8f79ea327300c3911634d33))

## 0.1.0 - 2026-04-08

### 💫 Features

- **config** Per-branch config protection support - ([c950fb5](https://github.com/noirbizarre/git-wipe/commit/c950fb59a8f810bfa2f7a726304ff691aece4833))
- **worktrunk** Delegate worktree removal to worktrunk when available ([#1](https://github.com/noirbizarre/git-wipe/issues/1)) - ([926c4bf](https://github.com/noirbizarre/git-wipe/commit/926c4bf1248ffe0b4e980409994142474be8de16))

### 🐛 Bug Fixes

- **ci** Fix changelog config for release-plz ([#4](https://github.com/noirbizarre/git-wipe/issues/4)) - ([2089e1a](https://github.com/noirbizarre/git-wipe/commit/2089e1a63fb96ab9f982d4beb5a2e1640e1f6005))
- **config** Support repositories with extensions.worktreeConfig enabled ([#3](https://github.com/noirbizarre/git-wipe/issues/3)) - ([64a2ffa](https://github.com/noirbizarre/git-wipe/commit/64a2ffaf66e5065d0ae6fe72cd1bb0c9a3016b0a))

### 🔨 Refactor

- Rename into Git Synchronizer / `git-sync` - ([5d59a1a](https://github.com/noirbizarre/git-wipe/commit/5d59a1a57b891fb183bced2304f0a99c3a6074ed))

### 📚 Documentation

- **readme** Document per-branch protection and worktrunk integration ([#2](https://github.com/noirbizarre/git-wipe/issues/2)) - ([efc11b2](https://github.com/noirbizarre/git-wipe/commit/efc11b2b0baac20776de74595d35e69a74281e7f))

## ❤️ New Contributors

* @noirbizarre made their first contribution in [#4](https://github.com/noirbizarre/git-wipe/pull/4)
