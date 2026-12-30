# Feature naming

PhotoCraft names its own raw-processing workspace **RAW Develop**, the adjustment **RAW Develop Filter**, and its raw preferences **RAW Defaults**. All 34 shipped non-English catalogs use the new keys and localized labels.

## Compatibility boundary

The `filter.cameraRaw` command, raw preference IDs, Rust type names and serialized settings remain stable. Existing documents retain their own saved filter names. New filters get the neutral display name.

Adobe Camera Raw PSD/action descriptor class names, XMP namespaces and the settings-file compatibility descriptions are unchanged. Import/export mapping code and attribution are unchanged.

A Photoshop action's step name is stored in the action file, so a saved Camera Raw step keeps Photoshop's "Camera Raw Filter" wording and a loaded action round-trips unchanged. Only PhotoCraft's own step labels, menus and windows say RAW Develop Filter.

## Validation before readiness

Review menu and dialog layout in the supported interfaces, run the engine/UI tests and the existing PSD/action/XMP round-trip tests, and complete the normal platform gates. This is a feature naming change, not a legal determination.

The catalog cleanup removes 136 dormant rows for branded composer labels, PDF presets, old Photoshop defaults and the unused raw-opening label. No active non-localization call sites use those keys. Current PhotoCraft defaults and required compatibility descriptions remain intact. Regression guards cover production Rust display literals and catalog keys; explicit exceptions document interchange descriptions and identifiers.

## Outline Fill (paint.outlineFill)

The tool that fills or strokes a freehand, Alt-click, rectangle or ellipse outline, instead of selecting it, is the **Outline Fill Tool**. It sits in the Paint Bucket's group (key G).

Check of 2026-12-05 (standards/naming.md rule 4):

- *Owners' lists and web search:* no software trademark found for "Outline Fill". The phrase appears elsewhere only as an ordinary description, for example of a digitizing method in embroidery software.
- *Registers, 2026-12-08:* no mark named "Outline Fill" in any class. USPTO Trademark Search (`CM:"outline fill"`): no results. EUIPO TMview ("outline fill"): four figurative marks whose descriptions mention an outline and a fill; none is named Outline Fill. WIPO Global Brand Database (brand name "outline fill"): the closest matches are marks named "Outline" in unrelated classes.

This is a naming record, not a legal determination.

## Filter layers

A filter that stands in the layer stack on its own, applied to the layers beneath it, is a **filter
layer** (Layer › New Filter Layer, `docs/filter-layers.md`). The name describes the feature in
plain words and uses no other product's name for it.

## Agent (window.panel.agent)

Window › Agent is the panel where the person's own command-line agent works on the open document
with PhotoCraft's tools. The label is the shared panel's (craft-libs `craft-agent`), which FigCraft
uses too.

Check of 2026-12-20 (standards/naming.md rule 4): "Agent" is an ordinary descriptive word for a
program that acts for the person. Several unrelated editors and development tools name a panel or
mode that runs such a program "Agent" or "Agent panel" in this descriptive sense. No register search
was run for this single common word. This is a naming record, not a legal determination.

## Clarity and dehaze (layer.newAdjustmentLayer.clarityDehaze)

Layer › New Adjustment Layer › Clarity and dehaze… (#3470, #22746) and its Properties rows (Clarity, Dehaze) use plain descriptive words for local contrast and for removing haze. RAW Develop's Effects already names the same two controls so.

No trademark list or register was searched for these words. This is a naming record, not a legal determination.

## Light (layer.newAdjustmentLayer.light)

Layer › New Adjustment Layer › Light… (#6543) and its Properties rows (Exposure, Contrast, Highlights, Shadows, Whites, Blacks) use plain descriptive words for how bright a picture and its parts are. RAW Develop already names the same six controls so, under the same heading.

No trademark list or register was searched for these words. This is a naming record, not a legal determination.

## Grain (layer.newAdjustmentLayer.grain)

Layer › New Adjustment Layer › Grain… (#1748) and its Properties rows (Amount, Size, Roughness) use plain descriptive words for the film grain the layer adds.

Check of 2026-12-02 (standards/naming.md rule 4): no mark named or containing "Grain" on the reference application owner's published trademark list. Several unrelated photo editors use the word for the same effect, and PhotoCraft already uses it for a Filter Gallery filter. The USPTO, EUIPO/TMview and WIPO registers were not searched. This is a naming record, not a legal determination.

## Dynamic Text (type.dynamicText)

Type that is sized line by line to fill its text box is **Dynamic Text**, with the layouts Block,
Circle, Arch and Bow. The words describe what the type does: it follows its box as the text or the
box changes.

Check of 2026-12-22 (standards/naming.md rule 4):

- *Owner's trademark list:* the public trademark database of the company whose editor also uses the
  words doesn't list "Dynamic Text".
- *Web search:* no registration of the exact words was found; other products use "dynamic text"
  descriptively for text that changes or fits its area.
- *Registers:* USPTO, TMview and the WIPO Global Brand Database were not searched directly.

This is a naming record, not a legal determination.

## AI Fill (edit.generativeFill)

Edit › AI Fill… and its row in the selection tools' right-click menus (#17084) use the name the suite's
names list gives this feature (standards/naming.md). Both are greyed until the command exists (#41).

Check of 2026-12-22 (standards/naming.md rule 4): the names list marks "AI Fill" as US-checked on
2026-11-16 (the owner's trademark list and a US register search). The WIPO Global Brand Database
search the list still asks for was not run: its result page could not be read without a browser. This
is a naming record, not a legal determination.

## Compare with Original (view.compareWithOriginal)

View › Compare with Original (#28252) shows the image as it was opened beside the current one, with a
line between them that can be moved. The words say what it does. The line is the **Comparison Line**
and the options bar's button that ends the mode is **Close Comparison**. Its View dropdown (#28253) offers
**Split Left/Right**, **Split Top/Bottom** and **Original Only**, which describe what each one shows.

Check of 2026-12-24 (standards/naming.md rule 4):

- *Web search:* no product was found that uses the exact words as a feature name. Many photo tools use
  "compare", "original" and "before and after" as plain words for the same kind of view.
- *Decision:* the reference application's own name for its mode is not used.
- *Registers:* the owner's trademark list, USPTO, TMview and the WIPO Global Brand Database were not
  searched.

This is a naming record, not a legal determination.

## Plugins Panel and Manage Plugins (window.panel.plugins, plugin.manage)

The Plugins menu's **Plugins Panel** and **Manage Plugins…** are plain descriptions: a panel of the installed plug-ins, and
a window to manage them.

No trademark list or register was searched for these words. This is a naming record, not a legal determination.

## Performance Report (help.performanceReport)

Help › Performance Report… times PhotoCraft on the user's computer and writes the result to a file. The name is a plain
description of what it makes.

No trademark list or register was searched for these words. This is a naming record, not a legal determination.

## Clear Haze

**Filter › Clear Haze…** (`filter.clearHaze`) removes haze, fog and thin smoke. Checked on 2026-12-15 by web search only:

- "Remove Haze" is not used: Photoshop Elements has an Enhance › Remove Haze menu item, so our menu would copy its wording.
- "Dehaze" is not used as our label: it is the slider name in Adobe's raw tools. RAW Develop keeps its existing Dehaze slider.
- "Clear Haze" was not found as another product's feature name. It appears only as descriptive text (Evoto's "Clear Haze, Reveal Depth" page title). Other products name the same feature Haze Removal (Affinity Photo, Corel PaintShop Pro) or Dehaze (Luminar).

The USPTO, EUIPO and WIPO register searches in standards/naming.md rule 4 have not been run yet.

## Reduce Glare

**Filter › Reduce Glare…** (`filter.reduceGlare`) removes the veil of scattered light a bright light source lays over a photo. Checked on 2026-12-17 by web search only:

- "Reduce Glare" was not found as another product's feature name. Other products describe the job in ordinary words: Skylum's "remove glare from photos" page, Adobe's Reflection Removal (a different feature: reflections in glass), and a Topaz user request for "eyeglass glare removal".
- It follows PhotoCraft's own descriptive pattern (Filter › Noise › Reduce Noise).

The USPTO, EUIPO and WIPO register searches in standards/naming.md rule 4 have not been run yet.

## Reduce Lens Flare

**Filter › Reduce Lens Flare…** (`filter.reduceLensFlare`) fades lens ghosts and streaks inside a selection. Checked on 2026-12-17 by web search only:

- "Reduce Lens Flare" was not found as another product's feature name. It appears only as descriptive text: a YouCam Perfect article titled "How to Reduce Lens Flare" (which uses its object removal tool) and CapCut's "Remove Lens Flare From Photo" tool page. Photoshop tutorials use the Spot Healing Brush and Content-Aware Fill for the job, and Adobe forum users have asked for a flare remover.
- It pairs with Filter › Reduce Glare and follows PhotoCraft's own descriptive pattern (Filter › Noise › Reduce Noise).

The USPTO, EUIPO and WIPO register searches in standards/naming.md rule 4 have not been run yet.

## Blend Into Surface

**Filter › Distort › Blend Into Surface…** (`filter.blendIntoSurface`) makes a layer such as text look printed on the image under it, following its folds, light and weave. Checked on 2026-12-17 by web search only:

- "Blend Into Surface" was not found as another product's feature name. Other products name related features Harmonize (Photoshop, a generative re-lighting of a pasted object), Mockup (Illustrator) and Blend (Photoroom, a colour mix of two layers).
- It describes what the filter does in plain words and sits beside Displace in Filter › Distort.

The USPTO, EUIPO and WIPO register searches in standards/naming.md rule 4 have not been run yet.

## Place Lamps

**Filter › Render › Place Lamps…** (`filter.render.placeLamps`) lights a photo with up to three lamps placed in it, which cast shadows. Checked on 2026-12-23 by web search only:

- "Place Lamps" was not found as another product's feature name. Other products name related features Relight (Photoshop, Microsoft Photos, Boris FX Optics) and Light Depth (Luminar Neo).
- "Relight" stays with PhotoCraft's own filter of that name, which guesses the shape from brightness and needs no depth model. Place Lamps says what the person does: put lamps in the picture.
- Its **Finish with AI…** button lights the photo with the model the person chose for the shared AI finish tool. The words describe what it does and are not a feature name; "AI finish" is that tool's name in Set up AI. Its tick box **Remove Old Light Dots (With AI)** says what it does in the same way, and so does **Show Lamp**, which makes the lamp itself seen in the photo. **Mist**, a slider, is the plain word for what it adds.

The USPTO, EUIPO and WIPO register searches in standards/naming.md rule 4 have not been run yet.

## Paint on Surfaces

**Paint on Surfaces** (`paint.onSurfaces`) is a brush stroke that lies on the things in a photo. Checked on 2026-12-26 by web search only:

- "Paint on Surfaces" was not found as another product's feature name.
- It says what the stroke does in plain words, beside Blend Into Surface, which does the same for a layer such as text.

The USPTO, EUIPO and WIPO register searches in standards/naming.md rule 4 have not been run yet.

## Lay on Surface

**Layer › Lay on Surface…** (`layer.layOnSurface`) lays a layer's picture on the thing in a photo that is under it, as a sticker or as ink in skin. Checked on 2026-12-29 by web search only:

- "Lay on Surface" was not found as another product's feature name.
- The nearest is Storyboard Pro's "Create Layer on Surface", a tool that adds an empty drawing layer on a 3D model.
- It says what the command does in plain words, beside Paint on Surfaces, which does the same for a brush stroke.

The USPTO, EUIPO and WIPO register searches in standards/naming.md rule 4 have not been run yet.
