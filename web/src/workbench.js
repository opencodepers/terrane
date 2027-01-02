// Spectrum 2 workbench: every Terrane primitive in every state, rendered in
// four panes (dark/light x comfortable/compact). The same specimen exists in
// the desktop app (terrane-app --workbench OUT.png).
import { icon } from "./icons.js";

function sw(mods) {
  // Switch: wrapped in a label so the whole row is the hit target.
  return mods.map((m) => `<label class="s2-SwitchField"${m.disabled ? ' data-disabled="true"' : ""}><input class="s2-Switch${m.cls || ""}" type="checkbox"${m.checked ? " checked" : ""}${m.disabled ? " disabled" : ""} aria-label="${m.label}"><span>${m.label}</span></label>`).join("");
}
function cb(mods) {
  return mods.map((m) => `<label class="s2-CheckboxField"${m.disabled ? ' data-disabled="true"' : ""}><input class="s2-Checkbox${m.cls || ""}" type="checkbox"${m.checked ? " checked" : ""}${m.disabled ? " disabled" : ""} aria-label="${m.label}"><span>${m.label}</span></label>`).join("");
}
function slider(label, value, pct, extra = "") {
  return `<div class="wb-field"><input class="s2-Slider${extra}" type="range" min="0" max="100" value="${value}" style="--s2-slider-fill: ${pct}%" aria-label="${label}"></div>`;
}

function pane(mode, density) {
  const m = mode === "dark" ? "dark" : "light";
  const d = density === "compact" ? "compact" : "comfortable";
  const id = `${m}-${d}`;
  const btn = (kind, label, state, iconName = "") =>
    `<button class="s2-Button s2-Button--${kind}${state.cls || ""}" type="button"${state.disabled ? " disabled" : ""}>${iconName ? icon(iconName, 16) : ""}${label}</button>`;
  const states = [
    { name: "default", cls: "" },
    { name: "hover", cls: " is-hover" },
    { name: "down", cls: " is-down" },
    { name: "focus", cls: " is-focus" },
    { name: "disabled", cls: "", disabled: true },
  ];
  const btnRow = (kind, label) => `<div class="wb-row">${states.map((s) => btn(kind, label, s)).join("")}</div>`;
  return `
  <section class="wb-pane" data-color-mode="${m}" data-density="${d}" aria-label="Workbench ${m} ${d}" id="pane-${id}">
    <h2 class="wb-pane-title">${m} — ${d}</h2>

    <div class="wb-sec"><h3 class="wb-sec-title">Button: primary, secondary, accent, negative, quiet; default, hover, down, focus, disabled</h3>
      ${btnRow("primary", "Primary")}
      ${btnRow("secondary", "Secondary")}
      ${btnRow("accent", "Accent")}
      ${btnRow("negative", "Negative")}
      ${btnRow("quiet", "Quiet")}
      <div class="wb-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">Size S</button>
        <button class="s2-Button s2-Button--secondary" type="button">Size M</button>
        <button class="s2-Button s2-Button--secondary s2-Button--L" type="button">Size L</button>
        <button class="s2-Button s2-Button--accent" type="button">${icon("play", 16)}Generate</button>
      </div>
      <div class="wb-row">
        <button class="s2-Button s2-Button--secondary s2-Tooltip is-focus" type="button" data-tooltip="Full label when truncated" aria-label="Truncated button">Truncated label that is too long</button>
        <button class="s2-Button s2-Button--secondary s2-Tooltip" type="button" data-tooltip="S2 Tooltip on hover or focus" aria-label="Tooltip host">${icon("info", 16)}Tooltip</button>
      </div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">ActionButton: default, hover, selected, focus, disabled; small</h3>
      <div class="wb-row">
        <button class="s2-ActionButton" type="button" aria-label="Play">${icon("play", 16)}</button>
        <button class="s2-ActionButton is-hover" type="button" aria-label="Undo">${icon("undo", 16)}</button>
        <button class="s2-ActionButton is-selected" type="button" aria-label="Check" aria-pressed="true">${icon("check", 16)}</button>
        <button class="s2-ActionButton is-focus" type="button" aria-label="Gear">${icon("gear", 16)}</button>
        <button class="s2-ActionButton" type="button" aria-label="Disabled" disabled>${icon("trash", 16)}</button>
        <button class="s2-ActionButton s2-ActionButton--S" type="button" aria-label="Small">${icon("sync", 16)}</button>
        <span class="s2-Tooltip is-open" data-tooltip="S2 Tooltip">${icon("info", 16)}</span>
      </div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">TextField, SearchField, NumberField, Picker, Combobox: default, hover, focus, error, disabled</h3>
      <div class="wb-grid">
        <div class="wb-field"><input class="s2-TextField" type="text" value="alpine | seed 7" aria-label="Text field default"></div>
        <div class="wb-field"><input class="s2-TextField is-hover" type="text" value="Hover state" aria-label="Text field hover"></div>
        <div class="wb-field"><input class="s2-TextField is-focus" type="text" value="Focus state" aria-label="Text field focus"></div>
        <div class="wb-field"><input class="s2-TextField is-invalid" type="text" value="Invalid value" aria-invalid="true" aria-label="Text field error"><span class="s2-Field-error">Enter a seed between 1 and 4294967295.</span></div>
        <div class="wb-field"><input class="s2-TextField" type="text" value="Disabled field" disabled aria-label="Text field disabled"></div>
        <div class="wb-field"><input class="s2-SearchField" type="search" placeholder="Filter layers" aria-label="Search field"></div>
        <div class="wb-field"><input class="s2-NumberField" type="number" value="256" aria-label="Number field"></div>
        <div class="wb-field"><div class="s2-Picker"><select class="s2-Picker-input" aria-label="Picker"><option>Alpine</option><option>Island</option><option>Canyon</option></select></div></div>
        <div class="wb-field"><input class="s2-Combobox-input" type="text" value="al" role="combobox" aria-expanded="true" aria-label="Combobox"></div>
        <div class="wb-field"><label class="s2-Field-label" for="combo-${id}">Combobox open</label>
          <div class="s2-Combobox" data-open="true"><input class="s2-Combobox-input" id="combo-${id}" type="text" value="al" role="combobox" aria-expanded="true" aria-label="Combobox open">
            <ul class="s2-Combobox-list" role="listbox" aria-label="Generator suggestions"><li class="s2-Combobox-option" role="option" aria-selected="true">alpine</li><li class="s2-Combobox-option" role="option" aria-selected="false">badlands</li><li class="s2-Combobox-option" role="option" aria-selected="false">billow</li></ul>
          </div></div>
      </div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">Slider + NumberField + Picker: default, focus, disabled</h3>
      <div class="wb-grid">
        <div class="wb-field"><label class="s2-Field-label" for="s1-${id}">Strength</label>
          <div class="s2-Field-controls"><input class="s2-Slider" id="s1-${id}" type="range" min="0" max="100" value="42" style="--s2-slider-fill: 42%" aria-label="Strength"><input class="s2-NumberField" type="number" value="0.42" aria-label="Strength value"></div></div>
        <div class="wb-field"><label class="s2-Field-label" for="s2-${id}">Radius (focus)</label>
          <div class="s2-Field-controls"><input class="s2-Slider is-focus" id="s2-${id}" type="range" min="0" max="100" value="15" style="--s2-slider-fill: 15%" aria-label="Radius"><input class="s2-NumberField is-focus" type="number" value="0.15" aria-label="Radius value"></div></div>
        <div class="wb-field"><label class="s2-Field-label" for="s3-${id}">Disabled</label>
          <div class="s2-Field-controls"><input class="s2-Slider" id="s3-${id}" type="range" min="0" max="100" value="70" disabled aria-label="Disabled slider"><input class="s2-NumberField" type="number" value="0.70" disabled aria-label="Disabled value"></div></div>
        <div class="wb-field"><label class="s2-Field-label" for="p1-${id}">Map layer</label>
          <div class="s2-Picker"><select class="s2-Picker-input" id="p1-${id}" aria-label="Map layer"><option>Shaded</option><option>Height</option><option>Normal</option></select></div></div>
      </div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">Switch and Checkbox (row hit target): off, on, focus, disabled</h3>
      <div class="wb-row">${sw([{ label: "Off" }, { label: "On", checked: true }, { label: "Focus", checked: true, cls: " is-focus" }, { label: "Disabled", disabled: true }])}</div>
      <div class="wb-row">${cb([{ label: "Off" }, { label: "On", checked: true }, { label: "Focus", checked: true, cls: " is-focus" }, { label: "Disabled", disabled: true }])}</div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">Tabs and SegmentedControl: selected, hover, focus, disabled</h3>
      <div class="wb-row">
        <div class="s2-Tabs" role="tablist" aria-label="View mode">
          <button class="s2-Tab" type="button" role="tab" aria-selected="true">Terrain</button>
          <button class="s2-Tab is-hover" type="button" role="tab" aria-selected="false">Map</button>
          <button class="s2-Tab" type="button" role="tab" aria-selected="false" disabled>Mesh</button>
        </div>
        <div class="s2-SegmentedControl" role="radiogroup" aria-label="Density">
          <button class="s2-SegmentedControl-item" type="button" role="radio" aria-checked="${d === "comfortable"}">Comfortable</button>
          <button class="s2-SegmentedControl-item" type="button" role="radio" aria-checked="${d === "compact"}">Compact</button>
        </div>
        <div class="s2-SegmentedControl" role="radiogroup" aria-label="Disabled segmented">
          <button class="s2-SegmentedControl-item" type="button" role="radio" aria-checked="true">On</button>
          <button class="s2-SegmentedControl-item" type="button" role="radio" aria-checked="false" disabled>Disabled</button>
        </div>
      </div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">Disclosure, Section, PanelHeader</h3>
      <div class="s2-Section">
        <div class="s2-PanelHeader"><span class="s2-PanelHeader-title">Node graph</span><span class="s2-PanelHeader-note">9 nodes | 9 links</span><span class="s2-PanelHeader-actions"><button class="s2-ActionButton s2-ActionButton--S" type="button" aria-label="Fit graph">${icon("screen-full", 16)}</button><button class="s2-ActionButton s2-ActionButton--S" type="button" aria-label="Graph settings">${icon("gear", 16)}</button></span></div>
      </div>
      <details class="s2-Disclosure" open><summary class="s2-Disclosure-summary">Terrain source (expanded)</summary><div class="s2-Disclosure-body"><div class="s2-Field"><div class="s2-Field-head"><label class="s2-Field-label" for="f-${id}">Preset</label><span class="s2-Field-hint">built-in generator plus operations</span></div><div class="s2-Picker"><select class="s2-Picker-input" id="f-${id}" aria-label="Preset"><option>Alpine</option><option>Island</option></select></div></div></div></details>
      <details class="s2-Disclosure"><summary class="s2-Disclosure-summary is-hover">Grid and seed (collapsed, hover)</summary><div class="s2-Disclosure-body">Hidden body.</div></details>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">Card / layer list, scrollable List, empty state</h3>
      <div class="wb-grid">
        <div class="wb-col">
          <button class="s2-Card" type="button" aria-selected="true"><span class="s2-Card-thumbnail">${icon("image", 16)}</span><span class="s2-Card-body"><span class="s2-Card-title">Generate</span><span class="s2-Card-detail">Presets and custom generators</span><span class="s2-Card-detail">alpine | 256x256 | seed 7</span></span></button>
          <button class="s2-Card is-hover" type="button" aria-selected="false"><span class="s2-Card-thumbnail">${icon("zap", 16)}</span><span class="s2-Card-body"><span class="s2-Card-title">Erosion</span><span class="s2-Card-detail">Hydraulic and thermal droplets</span><span class="s2-Card-detail">not run yet</span></span></button>
          <button class="s2-Card is-focus" type="button" aria-selected="false"><span class="s2-Card-thumbnail">${icon("gear", 16)}</span><span class="s2-Card-body"><span class="s2-Card-title">Brush</span><span class="s2-Card-detail">Raise, lower, smooth, flatten</span><span class="s2-Card-detail">alive</span></span></button>
        </div>
        <div class="wb-col">
          <div class="wb-scroll s2-scroll"><ul class="s2-List" aria-label="Layer list"><li class="s2-ListItem" aria-selected="true"><span>Generate</span><span class="s2-Badge s2-Badge--accent">selected</span></li><li class="s2-ListItem is-hover"><span>Erosion</span><span>ready</span></li><li class="s2-ListItem"><span>Brush</span><span>idle</span></li><li class="s2-ListItem"><span>Views</span><span>terrain</span></li><li class="s2-ListItem"><span>Export</span><span>3 formats</span></li></ul></div>
          <div class="s2-EmptyState">No layer matches this filter.</div>
          <button class="s2-Button s2-Button--secondary" type="button" disabled>${icon("sync", 16)}Generating…</button>
        </div>
      </div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">NodeCard: default, hover, selected, focus, clipped title with tooltip; title and port rows never overlap</h3>
      <div class="wb-row">
        <div class="s2-NodeCard wb-node" tabindex="0"><div class="s2-NodeCard-header"><span class="s2-NodeCard-title">Generator</span><span class="s2-NodeCard-id">gen1</span></div><div class="s2-NodeCard-ports"><div class="s2-NodeCard-port"><span>mask</span><span>height</span></div><div class="s2-NodeCard-port"><span></span><span>scalar</span></div></div></div>
        <div class="s2-NodeCard wb-node is-selected" tabindex="0"><div class="s2-NodeCard-header"><span class="s2-NodeCard-title">Operation</span><span class="s2-NodeCard-id">op1</span></div><div class="s2-NodeCard-ports"><div class="s2-NodeCard-port"><span>height</span><span>height</span></div><div class="s2-NodeCard-port"><span>layer</span><span></span></div><div class="s2-NodeCard-port"><span>amount</span><span></span></div></div></div>
        <div class="s2-NodeCard wb-node is-focus" tabindex="0"><div class="s2-NodeCard-header"><span class="s2-NodeCard-title">A very long node title that is clipped</span><span class="s2-NodeCard-id">msk1</span></div><div class="s2-NodeCard-ports"><div class="s2-NodeCard-port"><span>height</span><span>mask</span></div><div class="s2-NodeCard-port"><span>protect</span><span></span></div></div></div>
      </div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">Table: header, hover, selected, numeric column, clipped cell</h3>
      <table class="s2-Table"><thead><tr><th scope="col">Map</th><th scope="col" class="is-numeric">Mean</th><th scope="col" class="is-numeric">Cells</th></tr></thead>
        <tbody>
          <tr><td>Height</td><td class="is-numeric">0.473</td><td class="is-numeric">65,536</td></tr>
          <tr aria-selected="true"><td>Flow</td><td class="is-numeric">0.120</td><td class="is-numeric">65,536</td></tr>
          <tr><td>A very long map name that must be clipped with an ellipsis</td><td class="is-numeric">0.088</td><td class="is-numeric">65,536</td></tr>
          <tr><td>Sediment</td><td class="is-numeric">-</td><td class="is-numeric">-</td></tr>
        </tbody></table>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">Badge and StatusLight</h3>
      <div class="wb-row">
        <span class="s2-Badge">Neutral</span><span class="s2-Badge s2-Badge--accent">Accent</span><span class="s2-Badge s2-Badge--positive">Ready</span><span class="s2-Badge s2-Badge--notice">Notice</span><span class="s2-Badge s2-Badge--negative">Error</span><span class="s2-Badge s2-Badge--info">Info</span>
      </div>
      <div class="wb-row">
        <span class="s2-StatusLight s2-StatusLight--positive"><span class="s2-StatusLight-dot"></span>positive</span>
        <span class="s2-StatusLight s2-StatusLight--notice"><span class="s2-StatusLight-dot"></span>notice</span>
        <span class="s2-StatusLight s2-StatusLight--negative"><span class="s2-StatusLight-dot"></span>negative</span>
        <span class="s2-StatusLight s2-StatusLight--info"><span class="s2-StatusLight-dot"></span>informative</span>
      </div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">Toolbar and StatusBar</h3>
      <div class="s2-Toolbar">
        <div class="s2-Toolbar-group"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("plus", 16)}New</button><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("upload", 16)}Open</button><button class="s2-Button s2-Button--primary s2-Button--S" type="button">${icon("download", 16)}Save</button></div>
        <span class="s2-Divider" aria-hidden="true"></span>
        <div class="s2-Toolbar-group"><button class="s2-ActionButton s2-ActionButton--S" type="button" aria-label="Undo" disabled>${icon("undo", 16)}</button><button class="s2-ActionButton s2-ActionButton--S" type="button" aria-label="Redo" disabled>${icon("redo", 16)}</button><button class="s2-Button s2-Button--accent s2-Button--S" type="button">${icon("play", 16)}Generate</button></div>
      </div>
      <div class="s2-StatusBar"><span class="s2-StatusBar-item">Terrane core 1.4.0</span><span class="s2-StatusBar-item">grid 512x512</span><span class="s2-StatusBar-item">renderer WebGL 2</span><span class="s2-StatusBar-item">local save | slot 1</span><span class="s2-StatusBar-item">step <b>12</b> ms</span><span class="s2-StatusBar-item">limits: grid 64-4096 | 1,024 MiB budget</span></div>
    </div>

    <div class="wb-sec"><h3 class="wb-sec-title">Toast, Tooltip, InlineAlert, Dialog, SplitPane</h3>
      <div class="wb-row">
        <span class="s2-Toast s2-Toast--static" role="status">Toast: saved to slot 1</span>
        <span class="s2-Badge s2-Badge--info">loading state: Generating…</span>
      </div>
      <div class="s2-InlineAlert"><strong>InlineAlert:</strong> a quiet well for reports and status.</div>
      <div class="wb-dialog-wrap">
        <div class="s2-Dialog"><div class="s2-Dialog-header"><h3 class="s2-Dialog-title">${icon("info", 16)}About this web build</h3><button class="s2-ActionButton s2-CloseButton" type="button" aria-label="Close dialog">${icon("x", 16)}</button></div><div class="s2-Dialog-body"><div class="s2-Field"><div class="s2-Field-head"><label class="s2-Field-label" for="dlg-${id}">Search</label><span class="s2-Field-hint">dialog body field</span></div><input class="s2-TextField" id="dlg-${id}" type="text" value="Dialog body text field" aria-label="Dialog field"></div></div></div>
      </div>
      <div class="s2-SplitPane wb-split"><div class="s2-SplitPane-pane">First pane (layers)</div><div class="s2-SplitPane-divider" role="separator" aria-orientation="vertical"></div><div class="s2-SplitPane-pane">Second pane (inspector)</div></div>
    </div>
    <div class="wb-sec"><h3 class="wb-sec-title">Project library: folder rows, tag chips, slot cards (active, unfiled with tag error), search and filter, empty state</h3>
      <div class="wb-grid">
        <div class="wb-lib-stack">
          <div class="wb-lib-folder"><span class="wb-lib-folder-name">Alpine</span><span class="wb-lib-folder-count">2 slots</span><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">Rename</button><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("trash", 16)}Delete</button></div>
          <div class="wb-lib-folder"><span class="wb-lib-folder-name">Coast</span><span class="wb-lib-folder-count">1 slot</span><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">Rename</button><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("trash", 16)}Delete</button></div>
          <div class="wb-lib-row"><input class="s2-SearchField" type="search" placeholder="Search slots and tags" aria-label="Search slots and tags"></div>
          <div class="wb-lib-row"><div class="s2-Picker"><select class="s2-Picker-input" aria-label="Folder filter"><option>All folders</option><option>Alpine</option><option>Unfiled</option></select></div></div>
          <div class="wb-lib-row"><input class="s2-TextField is-invalid" type="text" value="Alpine" aria-invalid="true" aria-label="Folder name duplicate"><button class="s2-Button s2-Button--primary s2-Button--S" type="button">Add folder</button></div>
          <span class="s2-Field-error">A folder named 'Alpine' already exists.</span>
          <div class="s2-InlineAlert"><strong>No saved slot matches</strong> folder “Coast” + tag “snow”.</div>
        </div>
        <div class="wb-lib-stack">
          <div class="s2-Card wb-lib-slot is-active">
            <div class="wb-lib-slot-head"><input class="s2-TextField" type="text" value="Alpine ridge" aria-label="Slot name"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">Rename</button></div>
            <div class="wb-lib-meta">Alpine ridge (slot 1): 1,310,966 bytes · 256×256 · 1 undo / 0 redo · 01:20:00 UTC · <span class="s2-Badge s2-Badge--accent">active</span></div>
            <div class="wb-lib-row"><label class="s2-Field-label" for="wb-lib-folder-sel-${id}">Folder</label><div class="s2-Picker"><select class="s2-Picker-input" id="wb-lib-folder-sel-${id}" aria-label="Folder"><option selected>Alpine</option><option>Unfiled</option></select></div></div>
            <div class="wb-lib-tags"><span class="s2-Badge s2-Badge--info wb-lib-tag">snow<button class="s2-ActionButton s2-ActionButton--S" type="button" aria-label="Remove tag snow">${icon("x", 12)}</button></span><span class="s2-Badge s2-Badge--info wb-lib-tag">alpine<button class="s2-ActionButton s2-ActionButton--S" type="button" aria-label="Remove tag alpine">${icon("x", 12)}</button></span></div>
            <div class="wb-lib-row"><input class="s2-TextField" type="text" placeholder="Add tag" aria-label="Add tag"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">Add tag</button></div>
            <div class="wb-row"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button" disabled>Open slot</button><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("trash", 16)}Delete slot</button></div>
          </div>
          <div class="s2-Card wb-lib-slot">
            <div class="wb-lib-slot-head"><input class="s2-TextField" type="text" value="Island" aria-label="Slot name"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">Rename</button></div>
            <div class="wb-lib-meta">Island (slot 2): 498,240 bytes · 128×128 · 0 undo / 0 redo · 01:21:00 UTC</div>
            <div class="wb-lib-row"><label class="s2-Field-label" for="wb-lib-folder-sel2-${id}">Folder</label><div class="s2-Picker"><select class="s2-Picker-input" id="wb-lib-folder-sel2-${id}" aria-label="Folder"><option>Alpine</option><option selected>Unfiled</option></select></div></div>
            <div class="wb-lib-tags"><span class="wb-lib-no-tags">No tags</span></div>
            <div class="wb-lib-row"><input class="s2-TextField" type="text" placeholder="Add tag" aria-label="Add tag to Island"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">Add tag</button></div>
            <div class="wb-row"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">Open slot</button><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("trash", 16)}Delete slot</button></div>
          </div>
        </div>
      </div>

    <div class="wb-sec" data-wb-case="masks-splat"><h3 class="wb-sec-title">Masks and splat: layer list (active, hover), generator and operation fields, splat weights, 8-bit splat export, over-budget refusal</h3>
      <div class="wb-grid">
        <div class="wb-col">
          <div class="wb-scroll s2-scroll"><ul class="s2-List" aria-label="Mask layers">
            <li class="s2-ListItem" aria-selected="true"><span>slope</span><span class="s2-Badge s2-Badge--accent">selected</span></li>
            <li class="s2-ListItem is-hover"><span>noise</span><span>mean 0.500</span></li>
            <li class="s2-ListItem"><span>painted</span><span>mean 0.250</span></li>
          </ul></div>
          <div class="wb-row"><span class="s2-Badge s2-Badge--positive">rock 0.42</span><span class="s2-Badge s2-Badge--info">grass 0.38</span><span class="s2-Badge s2-Badge--notice">sand 0.20</span></div>
        </div>
        <div class="wb-col">
          <div class="wb-field"><label class="s2-Field-label" for="ms-gen-${id}">Generator</label><div class="s2-Picker"><select class="s2-Picker-input" id="ms-gen-${id}" aria-label="Mask generator"><option>Slope</option><option>Noise</option><option>Painted layer</option></select></div></div>
          <div class="wb-field"><label class="s2-Field-label" for="ms-op-${id}">Operation</label><div class="s2-Picker"><select class="s2-Picker-input" id="ms-op-${id}" aria-label="Mask operation"><option>Levels</option><option>Blur</option><option>Combine with second mask</option></select></div></div>
          <div class="wb-field"><label class="s2-Field-label" for="ms-splat-${id}">Splat material</label><div class="s2-Picker"><select class="s2-Picker-input" id="ms-splat-${id}" aria-label="Splat material"><option>rock</option><option>grass</option></select></div></div>
          <div class="wb-row">
            <button class="s2-Button s2-Button--primary s2-Button--S" type="button">${icon("play", 16)}Generate mask</button>
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">Assign to material</button>
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("download", 16)}Splat PNG (8-bit)</button>
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" disabled>Delete mask</button>
          </div>
          <div class="s2-InlineAlert"><strong>Refused:</strong> mask generate refused: about 1,153 MiB resident (768 MiB terrain + undo, 128 MiB session copy, 192 MiB masks and splat held, 64 MiB new allocation, 1 MiB preview), above the 1,024 MiB browser budget. Nothing was allocated.</div>
        </div>
      </div>
    <div class="wb-sec" data-wb-case="paths"><h3 class="wb-sec-title">Rivers and roads path editor: selected/disabled path buttons, snap switch, draft/selected points, parameter rows, carve report, mask badges</h3>
      <div class="wb-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" type="button">River 1 · 3 pts</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">River 2 · 2 pts</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S is-hover" type="button">Road 1 · 3 pts</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" disabled>Delete point</button>
      </div>
      <div class="wb-grid">
        <div class="wb-field"><label class="s2-Field-label" for="pr-${id}">Bed slope</label><div class="s2-Field-controls"><input class="s2-Slider" id="pr-${id}" type="range" min="0" max="100" value="20" style="--s2-slider-fill: 20%" aria-label="Bed slope"><input class="s2-NumberField" type="number" value="0.02" aria-label="Bed slope value"></div></div>
        <div class="wb-field"><label class="s2-Field-label" for="pm-${id}">Cut/fill mode</label><div class="s2-Picker"><select class="s2-Picker-input" id="pm-${id}" aria-label="Cut/fill mode"><option>Cut and fill</option><option>Cut only</option><option>Fill only</option></select></div></div>
        <div class="wb-field"><input class="s2-SearchField" type="search" placeholder="Filter paths" aria-label="Filter paths"></div>
        <div class="wb-field"><label class="s2-SwitchField"><input class="s2-Switch" type="checkbox" checked aria-label="Snap points to the 1/64 grid"><span>Snap points to the 1/64 grid</span></label></div>
      </div>
      <p class="s2-Section-note tw-path-points">River 1: 3 points · point 2 selected · snap 1/64</p>
      <p class="s2-Section-note tw-path-points">River 2: 1 point · draft (needs 2 points to carve)</p>
      <div class="wb-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" type="button">Carve rivers</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">View river mask</button>
        <span class="s2-Badge s2-Badge--accent">river-carved</span><span class="s2-Badge s2-Badge--notice">road-carved</span>
      </div>
      <div class="s2-InlineAlert"><strong>Carve report:</strong> River 1: 665 cells carved, max cut 12.400 m, mean cut 3.100 m</div>
    </div>
    <div class="wb-sec" data-wb-case="colour-stack"><h3 class="wb-sec-title">Colour and textures: albedo layer list (selected, hover, disabled), kind and blend pickers, opacity slider, PNG texture import and mapping, channel selects, preview buttons, digest and memory plan</h3>
      <div class="wb-grid">
        <div class="wb-col">
          <div class="wb-scroll s2-scroll"><ul class="s2-List" aria-label="Albedo layers">
            <li class="s2-ListItem" aria-selected="true"><span>base · colour · blend normal</span><span class="s2-Badge s2-Badge--accent">selected</span></li>
            <li class="s2-ListItem is-hover"><span>slopes · slope 20..55° · blend multiply</span><span>opacity 0.80</span></li>
            <li class="s2-ListItem"><span>grass texture · tiling 3 · rotation 25° · triplanar</span><span>off</span></li>
          </ul></div>
          <div class="s2-Field"><label class="s2-Field-label" for="cs-op-${id}">Opacity</label><div class="s2-Field-controls"><input class="s2-Slider" id="cs-op-${id}" type="range" min="0" max="100" value="75" style="--s2-slider-fill: 75%" aria-label="Layer opacity"><input class="s2-NumberField" type="number" min="0" max="1" step="0.05" value="0.75" aria-label="Layer opacity value"></div></div>
          <div class="s2-InlineAlert">Digest 7f0e1a2b3c4d5e6f · 6 layers · 3 textures · 12,288 bytes of texture pixels · bake 1,048,576 bytes · plan 224.0 / 1024 MiB</div>
        </div>
        <div class="wb-col">
          <div class="wb-field"><label class="s2-Field-label" for="cs-kind-${id}">Albedo layer kind</label><div class="s2-Picker"><select class="s2-Picker-input" id="cs-kind-${id}" aria-label="Albedo layer kind"><option>Colour</option><option>Slope</option><option>Height</option><option>Noise</option><option>Splat mask</option><option selected>PNG texture</option></select></div></div>
          <div class="wb-field"><label class="s2-Field-label" for="cs-blend-${id}">Blend mode</label><div class="s2-Picker"><select class="s2-Picker-input" id="cs-blend-${id}" aria-label="Albedo blend mode"><option>normal</option><option>multiply</option><option>add</option><option>screen</option><option>overlay</option></select></div></div>
          <div class="wb-field"><label class="s2-Field-label" for="cs-tex-kind-${id}">Texture kind</label><div class="s2-Picker"><select class="s2-Picker-input" id="cs-tex-kind-${id}" aria-label="Texture kind"><option>albedo</option><option>roughness</option><option>normal</option></select></div></div>
          <div class="wb-field"><label class="s2-Field-label" for="cs-file-${id}">PNG file</label><input class="s2-TextField" id="cs-file-${id}" type="file" accept="image/png,.png" aria-label="PNG texture file"></div>
          <div class="s2-Field"><label class="s2-Field-label" for="cs-tiling-${id}">Tiling</label><div class="s2-Field-controls"><input class="s2-Slider" id="cs-tiling-${id}" type="range" min="0" max="100" value="30" style="--s2-slider-fill: 30%" aria-label="Texture tiling"><input class="s2-NumberField" type="number" min="0.01" max="64" step="0.25" value="3" aria-label="Texture tiling value"></div></div>
          <div class="s2-Field"><label class="s2-Field-label" for="cs-rot-${id}">Rotation degrees</label><div class="s2-Field-controls"><input class="s2-Slider" id="cs-rot-${id}" type="range" min="-180" max="180" value="25" style="--s2-slider-fill: 57%" aria-label="Texture rotation"><input class="s2-NumberField" type="number" min="-360" max="360" step="5" value="25" aria-label="Texture rotation value"></div></div>
          <div class="wb-row"><label class="s2-SwitchField"><input class="s2-Switch" type="checkbox" checked aria-label="Triplanar projection"><span>Triplanar projection</span></label></div>
          <div class="wb-row">
            <button class="s2-Button s2-Button--primary s2-Button--S" type="button">${icon("play", 16)}Add albedo layer</button>
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("download", 16)}Import PNG</button>
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("image", 16)}Preview albedo</button>
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" disabled>Remove layer</button>
          </div>
        </div>
      </div>
    </div>
    <div class="wb-sec" data-wb-case="graph-plugin"><h3 class="wb-sec-title">Node graph plugin: plugin kind selected, picked .wasm/.wat file field, loaded plugin picker with ABI version, plugin node row, loaded and refused alerts</h3>
      <div class="wb-grid">
        <div class="wb-col">
          <div class="wb-field"><label class="s2-Field-label" for="gp-kind-${id}">Kind</label><div class="s2-Picker"><select class="s2-Picker-input" id="gp-kind-${id}" aria-label="Graph node kind"><option>Generator (fBm)</option><option>Operation (blend 0.5)</option><option selected>Plugin (sandboxed WASM)</option><option>Output</option></select></div></div>
          <div class="wb-field"><label class="s2-Field-label" for="gp-file-${id}">Plugin file</label><input class="s2-TextField" id="gp-file-${id}" type="file" accept=".wasm,.wat" aria-label="Plugin file"></div>
          <div class="wb-field"><label class="s2-Field-label" for="gp-loaded-${id}">Loaded plugin</label><div class="s2-Picker"><select class="s2-Picker-input" id="gp-loaded-${id}" aria-label="Loaded plugin"><option selected>terrain_terrace.wasm · ABI v1</option></select></div></div>
          <div class="wb-row">
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("plus", 16)}Add node</button>
            <button class="s2-Button s2-Button--primary s2-Button--S" type="button">${icon("play", 16)}Evaluate graph</button>
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" disabled>Remove node</button>
          </div>
        </div>
        <div class="wb-col">
          <div class="s2-InlineAlert">Digest 7f0e1a2b3c4d5e6f · 3 nodes · 2 connections · valid</div>
          <ul class="s2-List" aria-label="Graph nodes">
            <li class="s2-ListItem" aria-selected="true"><span>plg1 · plugin · plugin terrain_terrace.wasm</span><span class="s2-Badge s2-Badge--accent">selected</span></li>
            <li class="s2-ListItem"><span>gen1 · generator · heightfield</span><span>output root</span></li>
            <li class="s2-ListItem"><span>out1 · output · output</span><span>required</span></li>
          </ul>
          <div class="s2-InlineAlert">Plugin 'terrain_terrace.wasm' loaded: 560 bytes, ABI v1; runs through the shared core sandbox</div>
          <div class="s2-InlineAlert" role="alert">Refused: plugin load failed: plugin rejected: invalid WebAssembly or WAT</div>
          <p class="s2-Section-note">Plugin bytes stay in this browser session. Desktop runs the same ABI from a file path; the browser sends picked bytes to <code>terrane_core::plugin::apply_plugin_bytes</code> with the same fuel and memory limits.</p>
        </div>
      </div>
    </div>
    <div class="wb-sec" data-wb-case="interchange-maps"><h3 class="wb-sec-title">Interchange: RAW32 map picker and download, glTF folder and ZIP file fields, import buttons, imported and refused alerts</h3>
      <div class="wb-grid">
        <div class="wb-col">
          <div class="wb-field"><label class="s2-Field-label" for="im-map-${id}">RAW32 map</label><div class="s2-Picker"><select class="s2-Picker-input" id="im-map-${id}" aria-label="RAW32 map"><option selected>normal</option><option>shaded</option><option>colour</option><option>flow</option></select></div></div>
          <div class="wb-row"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("download", 16)}Download RAW32 map</button></div>
          <p class="s2-Section-note">RAW32 writes little-endian float32: height keeps its existing layout; normal, shaded and colour write 3 channels; flow, erosion, deposition, wetness and sediment write 1 channel; a missing erosion map is refused clearly.</p>
        </div>
        <div class="wb-col">
          <div class="wb-field"><label class="s2-Field-label" for="im-folder-${id}">glTF folder</label><input class="s2-TextField" id="im-folder-${id}" type="file" aria-label="glTF folder" webkitdirectory multiple></div>
          <div class="wb-field"><label class="s2-Field-label" for="im-zip-${id}">glTF ZIP</label><input class="s2-TextField" id="im-zip-${id}" type="file" aria-label="glTF ZIP"></div>
          <div class="wb-row"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("upload", 16)}Import glTF folder</button><button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("upload", 16)}Import glTF ZIP</button></div>
          <div class="s2-InlineAlert">Imported GLTF mesh 'scene': 1 triangles, 3 vertices</div>
          <div class="s2-InlineAlert" role="alert">Refused: cannot read glTF image 0 'missing.png': file is not in the picked folder or ZIP</div>
        </div>
      </div>
    </div>
    <div class="wb-sec" data-wb-case="brush-erode"><h3 class="wb-sec-title">Erosion brush: Erode (simulation) selected in the Brush panel, radius and strength fields, Undo/Redo, last-dab report with the map layers</h3>
      <div class="wb-grid">
        <div class="wb-col">
          <div class="wb-field"><label class="s2-Field-label" for="be-tool-${id}">Tool</label><div class="s2-Picker"><select class="s2-Picker-input" id="be-tool-${id}" aria-label="Brush tool"><option>Raise</option><option>Lower</option><option>Smooth</option><option>Flatten</option><option selected>Erode (simulation)</option></select></div></div>
          <p class="s2-Section-note">Erode (simulation) runs a deterministic local erosion pass under the brush: it moves material down slopes inside the brush footprint, updates the terrain height layer and adds the removed and deposited amounts to the erosion and deposition map layers.</p>
        </div>
        <div class="wb-col">
          <div class="wb-field"><label class="s2-Field-label" for="be-radius-${id}">Radius</label><div class="s2-Field-controls"><input class="s2-Slider" id="be-radius-${id}" type="range" min="0" max="100" value="30" style="--s2-slider-fill: 30%" aria-label="Radius"><input class="s2-NumberField" type="number" value="0.18" aria-label="Radius value"></div></div>
          <div class="wb-field"><label class="s2-Field-label" for="be-strength-${id}">Strength</label><div class="s2-Field-controls"><input class="s2-Slider" id="be-strength-${id}" type="range" min="0" max="100" value="100" style="--s2-slider-fill: 100%" aria-label="Strength"><input class="s2-NumberField" type="number" value="1" aria-label="Strength value"></div></div>
          <div class="wb-row">
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("undo", 16)}Undo</button>
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button">${icon("redo", 16)}Redo</button>
            <span class="s2-Badge s2-Badge--info">erosion layer</span><span class="s2-Badge s2-Badge--notice">deposition layer</span>
          </div>
        </div>
      </div>
      <div class="s2-InlineAlert"><strong>Last dab</strong> tool erode · affected 1,240 cells · changed 1,186 · max Δ 0.0812 · mean Δ -0.0004; erosion and deposition map layers updated</div>
    </div>
  </section>`;
}

const root = document.getElementById("wb-root");
const panes = [["dark", "comfortable"], ["light", "comfortable"], ["dark", "compact"], ["light", "compact"]];
root.innerHTML = panes.map(([m, d]) => pane(m, d)).join("");
// Show the tooltip specimen open (it is the [data-tooltip] next to the tooltip icon).
document.querySelectorAll(".wb-pane").forEach((p) => {
  const host = p.querySelector(".s2-Tooltip[data-tooltip='S2 Tooltip']");
  if (host) host.classList.add("is-open");
});
const tokens = getComputedStyle(document.documentElement);
document.getElementById("wb-meta").textContent =
  `tokens ${tokens.getPropertyValue("--s2-body-line-height") ? "15.9.1" : ""} | every primitive, every state, dark and light, comfortable and compact`;
