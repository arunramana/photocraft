# Feature naming

PhotoCraft names its own raw-processing workspace **RAW Develop**, the adjustment **RAW Develop Filter**, and its raw preferences **RAW Defaults**. All 34 shipped non-English catalogs use the new keys and localized labels.

## Compatibility boundary

The `filter.cameraRaw` command, raw preference IDs, Rust type names and serialized settings remain stable. Existing documents retain their own saved filter names. New filters get the neutral display name.

Adobe Camera Raw PSD/action descriptor class names, XMP namespaces and the settings-file compatibility descriptions are unchanged. Import/export mapping code and attribution are unchanged.

A Photoshop action's step name is stored in the action file, so a saved Camera Raw step keeps Photoshop's "Camera Raw Filter" wording and a loaded action round-trips unchanged. Only PhotoCraft's own step labels, menus and windows say RAW Develop Filter.

## Validation before readiness

Review menu and dialog layout in the supported interfaces, run the engine/UI tests and the existing PSD/action/XMP round-trip tests, and complete the normal platform gates. This is a feature naming change, not a legal determination.

The catalog cleanup removes 136 dormant rows for branded composer labels, PDF presets, old Photoshop defaults and the unused raw-opening label. No active non-localization call sites use those keys. Current PhotoCraft defaults and required compatibility descriptions remain intact. Regression guards cover production Rust display literals and catalog keys; explicit exceptions document interchange descriptions and identifiers.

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
