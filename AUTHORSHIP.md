# Authorship record

This file records the human design and review decisions behind this repository and the project it belongs to. Its author is Chethan Dandebala Venkatarama.

## Project decisions

These decisions by the author shape every Frequencies of Life repository.

| Date | Decision |
|---|---|
| 2026-10-24 | Designed the layered structure: Layer 0 repositories establish foundations, proved mathematically where possible and otherwise backed by references; each higher layer reuses the layers below it, up to contributions to music, computer science and biology. |
| 2026-10-24 | Required that the code be mathematically proved where possible and that every other claim carry an appropriate reference. |
| 2026-10-24 | Chose open-core licensing: Apache-2.0 for foundations, PolyForm Noncommercial for models and applications, and CC BY-NC for data and media. |
| 2026-10-24 | Chose free hosting on GitHub Pages under a personal account, with a later move to a custom domain. |
| 2026-11-07 | Chose to build at full scope in sprints and to publish one article a day, under the series name Frequencies of Life. |
| 2026-11-07 | Made music and visuals the project's first direction, across six fields: short science-music videos, calm music with no health claims, education, accessibility, parents-to-be and museums. The author makes every creative choice; automation follows genre conventions and never copies anyone's music. Every interface is to be attractive, modern and distinctive, built from one shared design system, and accessible. |
| 2026-11-07 | Amended the licensing: music, audio and video releases are CC BY 4.0, and developer-facing tools and libraries are Apache-2.0 even in Layers 1 and 2. Data, articles and figures stay CC BY-NC 4.0. |

## Decisions for this repository

| Date | Decision |
|---|---|
| 2026-11-07 | Chose the licences of this repository: the music, audio, scores and manifests are CC BY 4.0; the code is PolyForm Noncommercial 1.0.0. |
| 2026-12-07 | Chose signal-core's SplitMix64 for every random number, in place of numpy's generator. The new render therefore does not match the earlier genesis.wav sample for sample: matching the earlier piece means the same structure (movements, layers, mappings) and the same event times wherever those do not depend on random draws. |
| 2026-12-07 | Decided that the continuous layers (the drone, pad and shimmer of movement II, and every other sound that is not a discrete note) are not events: they are recorded as render settings of the piece, not in sonification-core's manifest. A proper manifest extension waits for the sonification-manifest repository (Sprint 4). |

## Review log

| Date | What was reviewed | Outcome |
|---|---|---|
