# Prompt to heightmap

Terrane 0.6.0 turns a short text description into a **proposal**: a node graph,
terrain metadata, carved rivers and roads, splat materials, albedo layers and
placed mesh objects. A proposal never changes a file or the editor document
until you explicitly accept or apply it.

Two paths exist:

| Path | When used | Network | Model |
| --- | --- | --- | --- |
| Offline keyword rules | Default. Always used unless you pass a loopback model endpoint, and forced by `--offline`. | None | None |
| Optional local model | Only when you explicitly pass a loopback OpenAI-compatible endpoint (`--model-endpoint`, `model_endpoint` in MCP, `--prompt-model-endpoint` in the editor). | Loopback `http://` only (`localhost`, `127.0.0.0/8`, `[::1]`) | Chosen by you; no model is bundled or downloaded |

No API keys are read or stored. Terrane does not read model settings from
environment variables, has no default endpoint and makes no cloud calls. With
no endpoint flag, no network socket is opened at all; a test starts a local
listener, sets common model environment variables for the child process and
proves that `terrane prompt` makes zero connections.

## Offline keyword rules

The offline path is deterministic: the same text and seed give the same plan
bit for bit. It matches whole words and phrases, scores a small set of scene
presets and adds tools for explicit words. It is simple keyword matching, not
language understanding: unusual descriptions fall back to rolling hills.

| Scene preset | Trigger keywords | Carves | Splat materials | Albedo |
| --- | --- | --- | --- | --- |
| `mountain-river` | mountain/peak/ridge/alpine/snow plus river/stream/creek/valley | river (`river` mask) | grass, rock, snow | 3 layers |
| `alpine-peaks` | mountain/peak/ridge/alpine/snow without river words | none | grass, rock, snow | 3 layers |
| `desert-dunes` | desert/dune/dunes/sand/sandy/arid/oasis | none | sand, rock | 2 layers |
| `coastal-cliffs` | coast/coastal/beach/cliff/island/sea/ocean/shore/bay/lagoon | none | grass, sand, rock | 3 layers |
| `rolling-road` | road/road/highway/track/pass/route/street/trail (plus hill words) | road (`road` mask) | grass, forest, rock | 3 layers |
| `volcanic-crater-lake` | volcano/volcanic/crater/caldera (plus lake/pond/tarn) | none | ash, rock, snow | 3 layers |
| `canyon` | canyon/gorge/badlands/mesa/plateau | none | sand, rock | 2 layers |
| `rolling-hills` | hill/hills/rolling/meadow/plain/grass/forest/woodland or fallback | none | grass, forest, rock | 3 layers |

Extra words add work to any scene:

- `river`, `stream`, `creek`, `valley`: add a river carve and its mask.
- `road`, `highway`, `track`, `pass`, `route`, `street`, `trail`: add a road
  carve and its mask.
- `watchtower`/`tower`, `lighthouse`/`beacon`, `cabin`/`hut`/`house`: place a
  cylinder or box mesh object snapped to the terrain.

Examples:

| Description | Preset | Result |
| --- | --- | --- |
| `snowy mountain ridge with a river valley` | `mountain-river` | graph + river + splat + albedo |
| `desert dunes` | `desert-dunes` | graph + splat + albedo |
| `coastal cliffs with beach` | `coastal-cliffs` | graph + sea level + sand/rock splat |
| `rolling hills with a road over the pass` | `rolling-road` | graph + road + splat + albedo |
| `volcanic crater lake` | `volcanic-crater-lake` | inverted island caldera graph + lake sea level |

Each preset is a full recipe: generators (fBm, ridged, billow, island,
domain warp, gradient), operations (blend, invert, multiply, add, curve,
autolevel), hydraulic erosion and thermal erosion. The proposal embeds the
equivalent typed node graph, so accepting it leaves an editable graph in the
project. `terrane presets` lists the eight prompt presets under
`prompt_presets`.

## Optional local model

Terrane speaks the OpenAI-compatible chat completions HTTP API over plain
HTTP on loopback. The endpoint must be `http://localhost:<port>/...`,
`http://127.0.0.1:<port>/...` or `http://[::1]:<port>/...`. HTTPS, LAN and
internet hosts are rejected before any socket is opened.

Start a local server yourself, for example:

```bash
# llama.cpp server (OpenAI-compatible endpoint)
llama-server -m model.gguf --host 127.0.0.1 --port 8080

# Ollama with its OpenAI-compatible endpoint
ollama serve
ollama pull llama3.2
```

Then enable the model explicitly for one command:

```bash
terrane prompt --text "snowy mountain ridge with a river valley" \
  --model-endpoint http://127.0.0.1:8080/v1/chat/completions \
  --model my-local-model --json

# Ollama example
terrane prompt --text "desert dunes" \
  --model-endpoint http://127.0.0.1:11434/v1/chat/completions \
  --model llama3.2 --json
```

`--offline` wins when both flags are given.

The model is asked to reply with one JSON object (no prose). Terrane accepts
either:

- `{"preset": "<one of the eight prompt presets>", ...}` with optional `seed`,
  `height_scale_m`, `sea_level_m`, `world_size_m`, `rivers`, `roads`,
  `objects`, `materials`, `splats`, `albedo_layers` and `notes`; or
- `{"graph": <terrane-graph v1 object>, ...}` with optional rivers, roads,
  objects and materials.

The reply is parsed and validated with the same rules as offline plans. A
connection error, non-2xx response, invalid JSON or unknown preset is a clear
error; Terrane does not silently substitute an offline plan. The plan records
`source: "model"`, the model name, the loopback endpoint and a disclosure
sentence naming both.

**What was tested:** the model path was exercised against an in-process mock
OpenAI-compatible loopback server in unit, CLI, MCP and editor tests, and with
the small `crates/terrane-core/examples/mock_local_model.rs` server for the
benchmark. It was **not** run against a real local model (llama.cpp, Ollama or
another server) in the build VM, and no model output quality is claimed.

## Proposal schema

`PromptPlan` is JSON with `format: "terrane-prompt"` and `version: 1`:

- `text`, `seed`, `source` (`offline` or `model`), `model`, `endpoint`
- `disclosure`: plain sentence shown in CLI, MCP and editor output
- `keywords`, `preset`, `meta`, `graph`
- `rivers`, `roads`, `objects`
- `materials`, `splats`, `albedo_layers`
- `steps`: human-readable list of what would be done

Applying a plan is deterministic: evaluate the graph (generators, operations,
hydraulic erosion, thermal erosion), carve rivers, carve roads, create the
normalized splat map and albedo layers, then place and validate objects. The
result is a normal `.terrane` v5 project with the graph embedded. The project
format did not change in 0.6.0.

## CLI, MCP, batch and editor

```bash
# Preview only: prints disclosure, preset, steps and graph counts; writes nothing
terrane prompt --text "volcanic crater lake" --json

# Apply to a new project
terrane prompt --text "rolling hills with a road over the pass" --seed 7 \
  --apply --out road.terrane --size 1024 --json

# Batch job
# {"cmd": "prompt", "text": "desert dunes", "apply": true, "out": "dunes.terrane", "size": 512}
terrane batch --file jobs.json
```

MCP tools: `terrane_prompt_propose` (preview only, no writes) and
`terrane_prompt_apply` (writes the project). See [MCP.md](MCP.md).

Editor: the top-bar `Prompt` button opens the Prompt panel. Type a
description, press Enter or `Propose` to see the disclosure, preset, seed,
keywords, node and connection counts and each step. Nothing is applied until
you press `Accept`; accepting is one undo step and redo reapplies it. `Edit
(new seed)` advances the seed and proposes again; `Reject (Esc)` discards the
proposal without touching the document. The seed has `-` and `+` buttons.
Snapshot flags: `--prompt-panel`, `--prompt TEXT`, `--prompt-seed N`,
`--prompt-model-endpoint URL`, `--prompt-model NAME`.
