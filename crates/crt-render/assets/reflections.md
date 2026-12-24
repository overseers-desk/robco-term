# Reflection light maps

`rooms.png` is a 2 × 2 atlas of 1023 × 576 tiles. Read the tiles
left to right, then top to bottom. Each RGB channel holds one independent
monochrome exposure. The shader supplies colour, illumination and motion.
The upper left tile retains the original motel and patrol exposures. Its blue channel holds the updated containment passage.

| Tile | Red | Green | Blue |
| --- | --- | --- | --- |
| Upper left | Distant Atomic Flash | Patrol Lights Below | Containment Breach |
| Upper right | Summer Thunderstorm | Midnight Express | Volcanic Tremor |
| Lower left | Helicopter Searchlight | Tram 28 | Orbital Re-entry |
| Lower right | Photographic Flash | Auroral Substorm | Unused |

For the eight exposures from Summer Thunderstorm through Auroral Substorm, the built-in ImageGen tool received the
following common direction followed by the corresponding scene paragraph.
The individual renders were packed into the atlas at the original tile
resolution using greyscale luminance.

An original, cinematic monochrome black and white film still, wide landscape 16:9 edge to edge, to use as a luminance map for a reflection on monitor glass. The camera IS the monitor, looking outward straight into a real room at the seated operator facing camera, at a distance of about one metre. You cannot see any monitor, computer screen, frame, text, watermarks or UI. Subtle dark silhouette of one anonymous adult's head just left of center, centre of head at 43 percent across and 46 percent down the picture, top of hair at 28 percent height, shoulders and upper chest gradually disappearing into black at bottom. Face featureless and lost in deep black shadow except beautiful narrow rimlight outlining their hair and shoulders, looking straight at camera. No one else. The interior of the room behind them is extremely important, with crisp detailed side-lit objects at both edges. High contrast, atmospheric backlighting, deep blacks in foreground, many luminous middle greys and small bright whites, analog realism, 35mm film.

## Summer Thunderstorm

Miami apartment on a stormy night. A broad window in the upper-right opens on a sky glowing with distant sheet lightning, rain trails on glass, palm fronds whipping in the wind visible in silhouette. Breeze billows the sheer curtain at left, an old desk fan, houseplants and vinyl records near the left wall. Operator with loose short curly hair, wearing a tank top. No lightning bolts.

## Midnight Express

Tiny upstairs Japanese apartment by the elevated railway at night. Broad sliding windows with slim vertical wood mullions stretch across the background, glowing with diffuse light and streaky city bokeh. No train in sight. A clutter of books, little plants and tangled wires on shelves left and a hanging round lamp. Operator with straight bob and large headphones.

## Volcanic Tremor

Volcanologist working the night shift in a rugged Lanzarote observatory. A low wide panoramic window behind the operator overlooks jagged black volcanic ridges with a luminous plume of ash rising into the night sky on the far right. Hard-edged, low raking light through the window picks out rock samples, topographic map with pins, little seismograph and cables on bench on left. Figure wears a hood down and messy hair.

## Helicopter Searchlight

An atmospheric loft under police surveillance at night. Narrow horizontal venetian blinds cover the window on the right, pierced by brilliant oblique white light. Illuminated dust in the air. Steel shelves, hanging cables, crates, a white industrial fan on left. Short-haired operator in a zip jacket. No visible aircraft, no police.

## Tram 28

Late afternoon in an old Lisbon apartment. Tall open casement windows with wooden louvered shutters and lace curtain at right, sunlight raking across a wall tiled in intricate Portuguese azulejos, terracotta pots of geraniums, enamel coffee pot left. No street or vehicles visible. Seated woman with messy bun and small hoop earrings in silhouette.

## Orbital Re-entry

Mars outpost during a dust storm at dusk. Heavy riveted oval observation port on the upper right overlooking a hazy bright sky with dusty cliffs and the silhouettes of antenna dishes far away. Hard light catches ribbed hoses, panels, angular lockers, a hanging space helmet at left, quilted insulation. Operator wears a high collar and communications earpiece. No spacecraft visible.

## Photographic Flash

Inside a photographer's cramped darkroom. Bright bounce light from off-camera right catches dangling curled strips of 35mm negatives with distinct sprocket holes, little black and white photographs pegged to lines at head height, the chrome silhouette of an enlarger on the left, developing trays, bottles and a round safelight on the upper right. No windows. Operator wears glasses with just a glint of light on their edges. No legible writing.

## Auroral Substorm

Antarctic research station at night. Long horizontal observation window with rounded corners across most of the upper half, frosted edges, a few thin mullions. Behind it luminous gently rippling curtains of aurora in a starry sky over a low flat snowfield, tall radio antenna mast on the right. Seated adult wears a knit beanie and fur trimmed polar parka. Lit scientific instruments and stacked radios at left. Interior dark.


## Containment Breach

The built-in ImageGen tool edited the original blue channel of the first
tile with the prompt below. The shader adds the two moving lens highlights
in room coordinates. The other ten maps are unchanged.

Edit this monochrome film still for use as a computer glass reflection map. Preserve the exact wide 16:9 composition, same industrial bunker, pipes, gauges, wet floor, steam, open hatch and single bright beacon at x=76.5%, y=35%. Replace only the foreground operator’s helmet, face and clothes. The exact same seated front-facing human silhouette is now in a bulky sealed 1950s industrial hazmat hood and vintage black rubber gas mask, facing squarely into the camera, head still centered at x=45%. Two large round separate dark glass eyepieces with thin bright metal rims, almost black interiors with subtle curved reflections. Leave glass centers dark for animated specular highlights added later. Distinct short central respirator snout with concentric ridges, one asymmetric cylindrical filter canister at the cheek on the viewer's right. Absolutely no visible human skin, eyes or hair. The heavy crinkled rubberized fabric hood forms a continuous outline merging into broad sealed shoulders. Deep black silhouette overall, narrow brilliant backlit edges. Enough silver-grey raking light on the mask hardware and isolated folds in the hood that the gas mask reads instantly even when dimmed to a faint reflection. Realistic practical protective suit, restrained, haunting analog photography. No symbols, lettering, branding, glowing eyes, UI, border, extra people or color.
