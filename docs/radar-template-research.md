# Radar workspace design notes

The gallery adapts workflows documented by seven radar and weather applications. This is a review of published guides and interface examples. It does not measure task times or user preferences.

| Evidence | Decision for HookEcho |
| --- | --- |
| [RadarScope's getting started guide](https://radarscope.zendesk.com/hc/en-us/articles/8970695921170-Getting-Started) describes switching between single and dual panes. Its [product legend](https://radarscope.zendesk.com/hc/en-us/articles/8989474231058-Product-Legend) groups product and elevation selection. | **Compare** opens a linked pair from a single view, with product menus above each pane and one timeline below. **Station desk** keeps the product, tilt and scale together. Existing multi-pane views keep their products. |
| The [RadarOmega guide, page 16](https://www.radaromega.com/PDF/RadarOmegaUserGuide.pdf#page=16) shows a collapsed playback strip and expandable access to location, tower and other tools. | **Map focus** puts the controls behind a single tab row. **Field kit** gives Locate and Places dedicated buttons on one side so users can reach them without expanding a menu. |
| The [National Weather Service radar FAQ](https://www.weather.gov/radarfaq) describes warning overlays, map time, legends and location forecasts. | **Warning watch** separates the warning control from playback and leaves the color scale visible. **Local forecast** places Pin and Forecast on opposite sides of the timeline. A layout never changes alert filters or assumes a pin is a forecast request. |
| [Unidata AWIPS D2D](https://unidata.github.io/awips2/cave/d2d-perspective/) groups frame controls in the toolbar and provides separate resource and panel controls. | **Wide screen** uses a full-width upper timeline and keeps the station, products and legend on the right. The map retains an uninterrupted left edge. |
| [Windy's interface guide](https://community.windy.com/topic/27232/windy-39-is-here-learn-how-to-masterclass-new-features) explains keeping frequently used layers and map items handy. | **Layer explorer** pulls Layers out of the tools list and keeps a wide scale close to the map. Users can detach another favorite by dragging its button. |
| [WeatherModels](https://www.weathermodels.com/) highlights time navigation, speed and animation intervals. | **Replay studio** prioritizes scrub distance, with nearby product and scale controls for checking individual frames. It uses the existing scan times and loop speed. |
| [GR2Analyst's product guide](https://www.grlevelx.com/downloads/UserDefinedProducts_3.pdf#page=2) describes its Product/Tilt window. [RadarScope's shortcuts](https://radarscope.zendesk.com/hc/en-us/articles/8991008565906-Shortcuts) combine products and tilts in a quick picker. | **Storm structure** exposes Tilt and the existing 3D command next to the product grid. Entering a template does not launch a volume download. |

## How to evaluate the choices

Start from the same paused replay. In Compare, verify that two linked panes open, change one product and step both maps through a scan. In Replay studio, step back a scan and read its time and color key. In Warning watch, open the warning list and return to the same frame. Look for extra scrolling, accidental map movement and any loss of the active selection.

Resize a panel, switch templates and return. The split should be restored. Reset and undo, then narrow the window and widen it again. A temporary stack should never replace the saved desktop arrangement. My dock should still contain the user's original setup.
