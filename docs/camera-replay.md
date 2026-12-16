# Camera replay

[Documentation](README.md) · [Optional workbench](technical-reference.md#optional-full-workbench) · [Data sources](DATA.md)

Open **Camera replay** from the command palette or **Public camera streams**. Load the sample to try the controls, then choose **Seek radar to first capture**. Its three camera illustrations and thermometer readings are sample data from HookEcho. They use times from the May 20, 2013 Moore replay so they can follow the real KTLX radar timeline.

Import a `.json` camera archive you have permission to view. The replay selects the closest still within five minutes of the radar scan currently displayed, then shows the exact signed time difference. Equal distances favor the earlier capture. Vehicle readings are hidden until you enable them for the current archive. Export requires your confirmation that you have permission to share the stills and leaves vehicle readings out.

The [sample archive](../web/camera-replay-demo.hookecho-camera.json) is a complete example. Version 1 accepts one camera, its coordinates, a radar station, provider and permission text, and up to 48 stills. Each still has a distinct RFC 3339 `captured_at` and embedded JPEG or PNG in `image_base64`. Keep images within 640 × 640 pixels and files below 16 MiB. An optional `vehicle_readings` array holds up to eight `instrument`, `value`, `unit`, and RFC 3339 `observed_at` records per still. Each instrument timestamp must be within two minutes of the image. Optional `bearing` and `horizontal_fov` degrees are drawn at the camera pin when supplied.

Live highway streams and weather-camera feeds remain available from their existing camera cards. A camera archive uses only its embedded images and has no network or live-camera dependency.
