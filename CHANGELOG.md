# Changelog

## [0.19.2](https://github.com/khiet/grapevine/compare/grapevine-v0.19.1...grapevine-v0.19.2) (2026-12-10)


### Bug Fixes

* read only the latest run of each check for the CI state ([#190](https://github.com/khiet/grapevine/issues/190)) ([ec42920](https://github.com/khiet/grapevine/commit/ec42920da4ec993c8bc551a1f2d193e4d6b1cb71)), closes [#189](https://github.com/khiet/grapevine/issues/189)

## [0.19.1](https://github.com/khiet/grapevine/compare/grapevine-v0.19.0...grapevine-v0.19.1) (2026-11-30)


### Bug Fixes

* classify a GraphQL quota refusal once, with its reset time ([#184](https://github.com/khiet/grapevine/issues/184)) ([75079e5](https://github.com/khiet/grapevine/commit/75079e516c6de8299f09b2944d7ba62a82fd39ab)), closes [#183](https://github.com/khiet/grapevine/issues/183)
* fail the open PR fetch on a RATE_LIMITED error beside data ([#182](https://github.com/khiet/grapevine/issues/182)) ([d20459a](https://github.com/khiet/grapevine/commit/d20459a4fe257d206364706fcdffd8ebf6d0c561)), closes [#181](https://github.com/khiet/grapevine/issues/181)
* sync every watched repo within GitHub's per-query resource limit ([#174](https://github.com/khiet/grapevine/issues/174)) ([f993a1b](https://github.com/khiet/grapevine/commit/f993a1b70a3128d5746260a50fb7e1faaff3f738)), closes [#172](https://github.com/khiet/grapevine/issues/172)
* time a Copilot tasks rate limit by the documented reset rule ([#186](https://github.com/khiet/grapevine/issues/186)) ([938b32d](https://github.com/khiet/grapevine/commit/938b32dc90868da39802c56e4144d575c0146c09)), closes [#185](https://github.com/khiet/grapevine/issues/185)


### Performance

* fetch PR detail only for PRs that changed since the last sync ([#176](https://github.com/khiet/grapevine/issues/176)) ([2a8a593](https://github.com/khiet/grapevine/commit/2a8a593f31c30fc0e4e8eaf97200cfd772e1940c)), closes [#173](https://github.com/khiet/grapevine/issues/173)
* keep the PR details a failed repo did read ([#180](https://github.com/khiet/grapevine/issues/180)) ([1f7b669](https://github.com/khiet/grapevine/commit/1f7b6695d1b9bf79caecfc38301763e2fa063a0b)), closes [#178](https://github.com/khiet/grapevine/issues/178)

## [0.19.0](https://github.com/khiet/grapevine/compare/grapevine-v0.18.0...grapevine-v0.19.0) (2026-11-27)


### Features

* show the merge queue ETA on a queued row ([#169](https://github.com/khiet/grapevine/issues/169)) ([ea91640](https://github.com/khiet/grapevine/commit/ea9164088ac3c9216d7979703ef2802485e074e8)), closes [#168](https://github.com/khiet/grapevine/issues/168)

## [0.18.0](https://github.com/khiet/grapevine/compare/grapevine-v0.17.0...grapevine-v0.18.0) (2026-11-26)


### Features

* show a write on the row as soon as it is confirmed ([5978906](https://github.com/khiet/grapevine/commit/5978906cf34c0087ba344e43642638d835502f13)), closes [#166](https://github.com/khiet/grapevine/issues/166)
* snooze with a chosen limit, or with none ([#164](https://github.com/khiet/grapevine/issues/164)) ([a3fbf85](https://github.com/khiet/grapevine/commit/a3fbf853f9fe1bd02ff957444a17f130d5d5f39f)), closes [#163](https://github.com/khiet/grapevine/issues/163)


### Bug Fixes

* say a queued write once when a sync already carries its position ([9efff17](https://github.com/khiet/grapevine/commit/9efff170e02bbf88bff9c3a19022c27e64e17d1d)), closes [#166](https://github.com/khiet/grapevine/issues/166)

## [0.17.0](https://github.com/khiet/grapevine/compare/grapevine-v0.16.2...grapevine-v0.17.0) (2026-11-20)


### Features

* build the Merged section from GitHub's merged list ([#159](https://github.com/khiet/grapevine/issues/159)) ([6633770](https://github.com/khiet/grapevine/commit/6633770fd4cde198ba2ebc12fd6c7aff6a3121bc)), closes [#156](https://github.com/khiet/grapevine/issues/156)
* show Copilot task state on the row and count a task waiting for you ([#162](https://github.com/khiet/grapevine/issues/162)) ([c1042a0](https://github.com/khiet/grapevine/commit/c1042a0a908c2009cf3fb0979f6f277444f64460)), closes [#158](https://github.com/khiet/grapevine/issues/158)

## [0.16.2](https://github.com/khiet/grapevine/compare/grapevine-v0.16.1...grapevine-v0.16.2) (2026-11-18)


### Bug Fixes

* make the row action bar visible in dark mode ([#154](https://github.com/khiet/grapevine/issues/154)) ([975f6ed](https://github.com/khiet/grapevine/commit/975f6ed1aecbc81451c68c12329fb44627a63b78))

## [0.16.1](https://github.com/khiet/grapevine/compare/grapevine-v0.16.0...grapevine-v0.16.1) (2026-11-17)


### Bug Fixes

* call the Merged header action Dismiss all ([#150](https://github.com/khiet/grapevine/issues/150)) ([59b36ef](https://github.com/khiet/grapevine/commit/59b36ef149cdc3efdf693eaa5ca2e1f532e71760)), closes [#148](https://github.com/khiet/grapevine/issues/148)

## [0.16.0](https://github.com/khiet/grapevine/compare/grapevine-v0.15.0...grapevine-v0.16.0) (2026-11-16)


### Features

* merge, update branch and auto-merge from the row ([107e478](https://github.com/khiet/grapevine/commit/107e4786fbcd91c0886dd922c89c34db38509565)), closes [#142](https://github.com/khiet/grapevine/issues/142)
* show Draft as a plain word on the row, not a pill ([#145](https://github.com/khiet/grapevine/issues/145)) ([4b68cf7](https://github.com/khiet/grapevine/commit/4b68cf7023fde4d8e0d6f5fdff09af587a80d58d)), closes [#144](https://github.com/khiet/grapevine/issues/144)


### Bug Fixes

* bind a row's write to the commit it was confirmed at ([ae5b911](https://github.com/khiet/grapevine/commit/ae5b9119f8e7a281b2ee87c0e77b638c8aaa26ac)), closes [#142](https://github.com/khiet/grapevine/issues/142)

## [0.15.0](https://github.com/khiet/grapevine/compare/grapevine-v0.14.1...grapevine-v0.15.0) (2026-11-16)


### Features

* shorter row states, required-only thread blocker, deploy status in words ([#139](https://github.com/khiet/grapevine/issues/139)) ([73dc376](https://github.com/khiet/grapevine/commit/73dc3762de0cb69777ba205575eff384bb8784fc)), closes [#138](https://github.com/khiet/grapevine/issues/138)

## [0.14.1](https://github.com/khiet/grapevine/compare/grapevine-v0.14.0...grapevine-v0.14.1) (2026-11-13)


### Bug Fixes

* list keys work after a click drops focus ([#134](https://github.com/khiet/grapevine/issues/134)) ([cae7ce3](https://github.com/khiet/grapevine/commit/cae7ce34c8aa3f8d57a44245646e000419f3b25c)), closes [#133](https://github.com/khiet/grapevine/issues/133)

## [0.14.0](https://github.com/khiet/grapevine/compare/grapevine-v0.13.0...grapevine-v0.14.0) (2026-11-13)


### Features

* appearance setting for System, Light or Dark ([#132](https://github.com/khiet/grapevine/issues/132)) ([0caf1c8](https://github.com/khiet/grapevine/commit/0caf1c891a752e418dceffcbfb78efc95b776696)), closes [#131](https://github.com/khiet/grapevine/issues/131)
* design tokens, AA contrast and the grape accent ([#122](https://github.com/khiet/grapevine/issues/122)) ([6f99208](https://github.com/khiet/grapevine/commit/6f99208993b4a40aa72cadee2d19538efaa307ee)), closes [#115](https://github.com/khiet/grapevine/issues/115)
* keyboard navigation for the PR list ([#129](https://github.com/khiet/grapevine/issues/129)) ([6029b87](https://github.com/khiet/grapevine/commit/6029b87efc2d1a963f22a0321315b9ab4992540d)), closes [#121](https://github.com/khiet/grapevine/issues/121)
* labelled row action bar and right-click menu ([#127](https://github.com/khiet/grapevine/issues/127)) ([4e0c334](https://github.com/khiet/grapevine/commit/4e0c334202673be531104f8022dd2b1e25710ffe)), closes [#119](https://github.com/khiet/grapevine/issues/119)
* one worded state per row in place of the glyph cluster ([#126](https://github.com/khiet/grapevine/issues/126)) ([b5f9b72](https://github.com/khiet/grapevine/commit/b5f9b7261d4708ee539ed2b5590cb7eadec3664a)), closes [#118](https://github.com/khiet/grapevine/issues/118)
* pinned Todo section whose count equals the tray number ([#125](https://github.com/khiet/grapevine/issues/125)) ([03c88c3](https://github.com/khiet/grapevine/commit/03c88c344b22a46964a2ef5887026fb6d102d5f8)), closes [#117](https://github.com/khiet/grapevine/issues/117)
* quieter PR rows ([#130](https://github.com/khiet/grapevine/issues/130)) ([4c03478](https://github.com/khiet/grapevine/commit/4c03478791b40157bdc128f3fa61054cf51b33b4))
* row and chrome polish for the popover ([#124](https://github.com/khiet/grapevine/issues/124)) ([023ba33](https://github.com/khiet/grapevine/commit/023ba3314565e6ad857c5f30d5e20d9a674ee041)), closes [#116](https://github.com/khiet/grapevine/issues/116)
* Sync now button and status-bar footer ([#128](https://github.com/khiet/grapevine/issues/128)) ([5532b9c](https://github.com/khiet/grapevine/commit/5532b9ce855f0985aa1574f9212bad4ebaad18c5)), closes [#120](https://github.com/khiet/grapevine/issues/120)

## [0.13.0](https://github.com/khiet/grapevine/compare/grapevine-v0.12.0...grapevine-v0.13.0) (2026-11-12)


### Features

* a PR Copilot is fixing waits on Copilot, not on you ([#107](https://github.com/khiet/grapevine/issues/107)) ([7df909b](https://github.com/khiet/grapevine/commit/7df909b2f86145ac5673c51856edbf099b5bf196)), closes [#105](https://github.com/khiet/grapevine/issues/105)
* ask Copilot to resolve a merge conflict from the row ([#106](https://github.com/khiet/grapevine/issues/106)) ([1fef5f3](https://github.com/khiet/grapevine/commit/1fef5f3e1d126ff846d9d7be859e374586394311)), closes [#104](https://github.com/khiet/grapevine/issues/104)
* list Grapevine in the Ubuntu app switcher and dock ([#103](https://github.com/khiet/grapevine/issues/103)) ([5952ff5](https://github.com/khiet/grapevine/commit/5952ff504087f1a4bcf19924e3d7efccfb11630a)), closes [#102](https://github.com/khiet/grapevine/issues/102)
* show deploy status on Merged rows ([#111](https://github.com/khiet/grapevine/issues/111)) ([00ef4ce](https://github.com/khiet/grapevine/commit/00ef4ce1e61da996cf8bcac9ae237c1b1cfe2d62)), closes [#109](https://github.com/khiet/grapevine/issues/109)
* track the deploy of each merged PR ([#110](https://github.com/khiet/grapevine/issues/110)) ([3d0c238](https://github.com/khiet/grapevine/commit/3d0c2381e2a2d05505950709d3498b5ce5684358)), closes [#108](https://github.com/khiet/grapevine/issues/108)


### Bug Fixes

* float the snooze control over the timestamp instead of its own column ([#99](https://github.com/khiet/grapevine/issues/99)) ([1593d30](https://github.com/khiet/grapevine/commit/1593d304fdd9f91a0a8d286c1dbc731c14b1c90b))

## [0.12.0](https://github.com/khiet/grapevine/compare/grapevine-v0.11.0...grapevine-v0.12.0) (2026-11-12)


### Features

* ask for the password only on restart when updating on Ubuntu ([#94](https://github.com/khiet/grapevine/issues/94)) ([24ae2fb](https://github.com/khiet/grapevine/commit/24ae2fb5ff4a2017e0c8b1134307ae53f10b9845)), closes [#84](https://github.com/khiet/grapevine/issues/84)
* build and test Grapevine on Ubuntu ([#86](https://github.com/khiet/grapevine/issues/86)) ([6a55c92](https://github.com/khiet/grapevine/commit/6a55c9290a7b340fabc460b72f77b15c7fef193e)), closes [#78](https://github.com/khiet/grapevine/issues/78)
* launch at login on Ubuntu ([#88](https://github.com/khiet/grapevine/issues/88)) ([08fe47c](https://github.com/khiet/grapevine/commit/08fe47c51ff28c07f3558c2cf5f183df2da5341a)), closes [#79](https://github.com/khiet/grapevine/issues/79)
* open the popover from the tray menu on Ubuntu, pinned top-right ([#89](https://github.com/khiet/grapevine/issues/89)) ([3b467c8](https://github.com/khiet/grapevine/commit/3b467c89f1a353bad3a1e277f588269765bd4d8b)), closes [#80](https://github.com/khiet/grapevine/issues/80)
* publish a deb and one merged updater manifest on release ([#93](https://github.com/khiet/grapevine/issues/93)) ([514af9f](https://github.com/khiet/grapevine/commit/514af9f67001b0349362ace34c25561d85e6d8c4)), closes [#83](https://github.com/khiet/grapevine/issues/83)
* set the popover in the desktop's UI font on Ubuntu ([#91](https://github.com/khiet/grapevine/issues/91)) ([99b9a9b](https://github.com/khiet/grapevine/commit/99b9a9b53620e46be48d0904a0b8493a674e4d97)), closes [#82](https://github.com/khiet/grapevine/issues/82)
* show the running Grapevine on a second launch on Ubuntu ([#90](https://github.com/khiet/grapevine/issues/90)) ([de9460f](https://github.com/khiet/grapevine/commit/de9460ff9c723b09b4e85650dab97daed7dc9cd0)), closes [#81](https://github.com/khiet/grapevine/issues/81)

## [0.11.0](https://github.com/khiet/grapevine/compare/grapevine-v0.10.0...grapevine-v0.11.0) (2026-11-11)


### Features

* count only required checks as failing and show when a PR is ready to merge ([#73](https://github.com/khiet/grapevine/issues/73)) ([c250a1f](https://github.com/khiet/grapevine/commit/c250a1ff756d7af8c078ed1919e8feb51fc11ee3)), closes [#66](https://github.com/khiet/grapevine/issues/66)
* keep bot activity off the unread badge and file agent PRs under Mine ([#70](https://github.com/khiet/grapevine/issues/70)) ([3e0c879](https://github.com/khiet/grapevine/commit/3e0c87925f8d4cfeb1d0b3afc725e3b4937c178c)), closes [#64](https://github.com/khiet/grapevine/issues/64)
* make the tray number the count of PRs waiting on you ([#75](https://github.com/khiet/grapevine/issues/75)) ([ed80b00](https://github.com/khiet/grapevine/commit/ed80b00df000abe76636677678fa16d1a1681631)), closes [#68](https://github.com/khiet/grapevine/issues/68)
* mark and order rows by whose turn it is ([#74](https://github.com/khiet/grapevine/issues/74)) ([f021d58](https://github.com/khiet/grapevine/commit/f021d58f3523c1829b731165cbc9d87e20708c01)), closes [#67](https://github.com/khiet/grapevine/issues/67)
* mark PRs where your team was asked to review ([#72](https://github.com/khiet/grapevine/issues/72)) ([a30ab68](https://github.com/khiet/grapevine/commit/a30ab6816cbe56576403ffa1157ecdbafbd38b69)), closes [#65](https://github.com/khiet/grapevine/issues/65)
* snooze a row until it changes ([#76](https://github.com/khiet/grapevine/issues/76)) ([5e17f56](https://github.com/khiet/grapevine/commit/5e17f56b73e7d178d99cc4f494aab07e91badf03)), closes [#69](https://github.com/khiet/grapevine/issues/69)

## [0.10.0](https://github.com/khiet/grapevine/compare/grapevine-v0.9.2...grapevine-v0.10.0) (2026-11-10)


### Features

* show merge queue position on queued PR rows ([#50](https://github.com/khiet/grapevine/issues/50)) ([7b2a830](https://github.com/khiet/grapevine/commit/7b2a83025d8ef6b2cd7f9e1d645851144324db05)), closes [#49](https://github.com/khiet/grapevine/issues/49)

## [0.9.2](https://github.com/khiet/grapevine/compare/grapevine-v0.9.1...grapevine-v0.9.2) (2026-11-10)


### Bug Fixes

* open the popover on tray left click on macOS 27 ([#47](https://github.com/khiet/grapevine/issues/47)) ([ef79a5f](https://github.com/khiet/grapevine/commit/ef79a5f9b9d50375fa993f5ee92676779cbc535a)), closes [#46](https://github.com/khiet/grapevine/issues/46)

## [0.9.1](https://github.com/khiet/grapevine/compare/grapevine-v0.9.0...grapevine-v0.9.1) (2026-08-05)


### Bug Fixes

* declare LSUIElement so the app never launches as a Regular app ([#44](https://github.com/khiet/grapevine/issues/44)) ([aa2f8db](https://github.com/khiet/grapevine/commit/aa2f8dbd22f209420355670cc367864a2a2221f8))

## [0.9.0](https://github.com/khiet/grapevine/compare/grapevine-v0.8.0...grapevine-v0.9.0) (2026-08-01)


### Features

* green approved check in the row marker cluster ([#42](https://github.com/khiet/grapevine/issues/42)) ([dd2e289](https://github.com/khiet/grapevine/commit/dd2e28918e9e364f326c58730118a43874b6b2ef))

## [0.8.0](https://github.com/khiet/grapevine/compare/grapevine-v0.7.2...grapevine-v0.8.0) (2026-07-23)


### Features

* collapsible sections with Mine and All collapsed by default ([#41](https://github.com/khiet/grapevine/issues/41)) ([26c14ed](https://github.com/khiet/grapevine/commit/26c14ed30e93d7ec9824be813bd99fda1241b532))
* lead card metadata with the PR number, author on avatar hover ([#40](https://github.com/khiet/grapevine/issues/40)) ([7b0c37b](https://github.com/khiet/grapevine/commit/7b0c37bbc6d1533c32941584f6ed2d47baccac8b))
* move the unread badge onto the avatar corner ([#39](https://github.com/khiet/grapevine/issues/39)) ([cb486d1](https://github.com/khiet/grapevine/commit/cb486d1f1f0337bcf3ee58f76fa94cf6bc164b62))
* remove the files-changed count from PR rows ([#38](https://github.com/khiet/grapevine/issues/38)) ([564e467](https://github.com/khiet/grapevine/commit/564e4674137bf33b54305b95fb2b4f5406185b69))
* show blocked reasons as pills, flag behind-base and open threads ([#36](https://github.com/khiet/grapevine/issues/36)) ([24bc7d5](https://github.com/khiet/grapevine/commit/24bc7d5f6211d86b6127252f8b8b072ea3e9dd98))

## [0.7.2](https://github.com/khiet/grapevine/compare/grapevine-v0.7.1...grapevine-v0.7.2) (2026-07-22)


### Bug Fixes

* place PRs by GitHub's own involvement signal ([#34](https://github.com/khiet/grapevine/issues/34)) ([dc8abff](https://github.com/khiet/grapevine/commit/dc8abfff579bf439c147e0443967a930d2bc8a1a))

## [0.7.1](https://github.com/khiet/grapevine/compare/grapevine-v0.7.0...grapevine-v0.7.1) (2026-07-21)


### Bug Fixes

* only badge unread activity on your own and involved PRs ([#32](https://github.com/khiet/grapevine/issues/32)) ([9ebf154](https://github.com/khiet/grapevine/commit/9ebf154e1dd0a4af80297cd84e780b744b2865ad))

## [0.7.0](https://github.com/khiet/grapevine/compare/grapevine-v0.6.0...grapevine-v0.7.0) (2026-07-20)


### Features

* Browse and select watched repositories in settings ([#30](https://github.com/khiet/grapevine/issues/30)) ([e5cdffa](https://github.com/khiet/grapevine/commit/e5cdffa9abdc60baa3532aaf65d17b7271bfcea9))
* Show the outgoing review-request direction on Mine PRs ([#29](https://github.com/khiet/grapevine/issues/29)) ([25a630d](https://github.com/khiet/grapevine/commit/25a630d86f6487d246ccf096acd7d42ac143fff4))

## [0.6.0](https://github.com/khiet/grapevine/compare/grapevine-v0.5.0...grapevine-v0.6.0) (2026-07-19)


### Features

* auto-update the app via tauri-plugin-updater ([#28](https://github.com/khiet/grapevine/issues/28)) ([eec05cc](https://github.com/khiet/grapevine/commit/eec05cc64e8f615de6af0862f05cf4cbc609fc60))
* flag review-requested PRs with a marker in Participated ([#25](https://github.com/khiet/grapevine/issues/25)) ([458d846](https://github.com/khiet/grapevine/commit/458d846b8ef9a4d3aa9789c44bf74f6ec58042a2))

## [0.5.0](https://github.com/khiet/grapevine/compare/grapevine-v0.4.0...grapevine-v0.5.0) (2026-07-18)


### Features

* replace header title with a filter search bar ([#23](https://github.com/khiet/grapevine/issues/23)) ([b65041c](https://github.com/khiet/grapevine/commit/b65041cb812d5e0754a2bd14a683cfaebb9eddb9))

## [0.4.0](https://github.com/khiet/grapevine/compare/grapevine-v0.3.0...grapevine-v0.4.0) (2026-07-18)


### Features

* increase popover height to 680px for better content visibility ([80bcb7f](https://github.com/khiet/grapevine/commit/80bcb7fe261665a2876146f92e569dc04c864634))
* list launch-at-login under Open at Login via SMAppService ([36577b0](https://github.com/khiet/grapevine/commit/36577b065aa27bfadcc800e89c006d6a9f30c121))
* list launch-at-login under Open at Login via SMAppService ([94786c3](https://github.com/khiet/grapevine/commit/94786c34de80b405a70b3164cad6818311edbe19))

## [0.3.0](https://github.com/khiet/grapevine/compare/grapevine-v0.2.0...grapevine-v0.3.0) (2026-07-18)


### Features

* **github,ui:** blocked-PR dot and draft pill on the PR row ([9d15892](https://github.com/khiet/grapevine/commit/9d158925efde6910378e08163df7168229f8f990))
* **github:** CI status indicator on the PR row ([4d3146a](https://github.com/khiet/grapevine/commit/4d3146a9decb8659f5bbaf28b8e20a162cae497c))
* **github:** show organization avatar badge on each PR row ([388a018](https://github.com/khiet/grapevine/commit/388a018d0b5b7fe3a0671c5a7b5aa65e64cd9de8))
* **ui:** point the blocked-dot tooltip at the dot from its left ([d2f181e](https://github.com/khiet/grapevine/commit/d2f181e03a051f925aaaacfad9819d2664955e0d))
* **ui:** show the blocked-dot tooltip after 200ms instead of the native delay ([c0b6d31](https://github.com/khiet/grapevine/commit/c0b6d317975110c177ba57db6e9aaf8375cdd332))


### Bug Fixes

* **github:** order PRs by updated_at instead of created_at ([23e2f3d](https://github.com/khiet/grapevine/commit/23e2f3daf61be5f0080989a8119ad6ab433728c0))

## [0.2.0](https://github.com/khiet/grapevine/compare/grapevine-v0.1.0...grapevine-v0.2.0) (2026-07-17)


### Features

* group the All section into a slab per repo ([7f35a86](https://github.com/khiet/grapevine/commit/7f35a86ba3ce5d4d8db4daa2e1866792f8ef1746))
* live PR list synced from GitHub GraphQL ([6d565ce](https://github.com/khiet/grapevine/commit/6d565ce711ba4506f8443e49606ae1274441a723))
* merged section with manual dismiss ([d951d02](https://github.com/khiet/grapevine/commit/d951d0275e56a6d2483ed9cfde940562777277d0))
* merged section with manual dismiss and clear-all ([e4ced55](https://github.com/khiet/grapevine/commit/e4ced55c11d8f48a9229152db8f80702a0746f00))
* polish the PR row with avatar, username, updated timestamp, and red unread badge ([cf18bc3](https://github.com/khiet/grapevine/commit/cf18bc3031c0316ea1553bebf962875c4834c326))
* prefilled Create Token link and token scope verification ([9e5ce58](https://github.com/khiet/grapevine/commit/9e5ce58770242d49005fb2f09666867b94967daa))
* replace stock icons with the Trellis grape-merge design ([b7d8679](https://github.com/khiet/grapevine/commit/b7d86795be162fa7037031cc80cba7974f37fd33))
* replace stock icons with the Trellis grape-merge design ([62de1a0](https://github.com/khiet/grapevine/commit/62de1a065b0003f6ce2a4973324ae29e70f7ba5a))
* restyle the settings screen as card slabs matching the PR list ([c9fb968](https://github.com/khiet/grapevine/commit/c9fb9683ffbef1d5d2e2f0b21124e77c01d91a3a))
* scaffold Tauri v2 menubar app with tray-toggled React popover ([9d57412](https://github.com/khiet/grapevine/commit/9d574129921f3a592a9a80c28b238768a71a0fea))
* settings view with Keychain-stored PAT and validated repo watchlist ([fba4d36](https://github.com/khiet/grapevine/commit/fba4d36f73482c12582249c35a6c12a06b9767f5))
* sync robustness, configurable polling, and shell polish ([26db26b](https://github.com/khiet/grapevine/commit/26db26bb5d4f7bffb34a0eb79ec95b11776a506e))
* sync robustness, configurable polling, and shell polish PAVE-3612 ([d1cd625](https://github.com/khiet/grapevine/commit/d1cd625d469169fe89b312c18e44cb1f21faca0c))
* unread engine with per-PR badges, tray count, and mark-as-read ([e02a6de](https://github.com/khiet/grapevine/commit/e02a6defde6f144c6085d20df49ad144b7a7f827))
* unread engine with per-PR badges, tray count, and mark-as-read ([85c551d](https://github.com/khiet/grapevine/commit/85c551d6deb50334576df67cbb1d47a16309992b))


### Bug Fixes

* bold scope names in the token note and drop em dashes from copy ([afd90b1](https://github.com/khiet/grapevine/commit/afd90b1167bd6bad89a9c25060b4896085f6115f))
* center the avatar and unread badge against the PR row text ([ad602df](https://github.com/khiet/grapevine/commit/ad602df001492b7103032c1ebcaf41056f5ff8d2))
* clear the tray count with an empty title instead of None ([fc70d54](https://github.com/khiet/grapevine/commit/fc70d54dc9665d664eccc53a4933dfe18b530732))
* hover merged rows with the accent tint, not a grey darken ([3a8add6](https://github.com/khiet/grapevine/commit/3a8add6f97acb2a17f03b705894067159fa22021))
* render 52-week-old PR ages as 1y instead of 0y ([f48be4f](https://github.com/khiet/grapevine/commit/f48be4f5b024e640301bd987ba35292738257a71))
* tint the PR row hover with the accent instead of grey ([8b25dbf](https://github.com/khiet/grapevine/commit/8b25dbfe58f6edc2381fb5bd05e0e85328629332))
