---
title: Forecast tools
description: Find a weather window, check storm trends, compare model forecasts and explore the atmosphere at one point.
order: 2.25
---

Tap **Forecast tools** beside **Places** on the bottom bar. The button reads **Forecast** on smaller screens. Choose a saved place, the map center or a pin in [Analysis](/docs/storm-analysis/#compare-readings-at-one-point). Check the coordinates before opening a tool.

> Most tools use the latest guidance even while the radar replays an older scan. A briefing marked **Replay** uses the selected historical time and hides live hourly guidance.

## Find a two-hour window

Suppose you need two hours outside tomorrow. Start at the place where you’ll be working.

1. Choose **Local forecast → Hourly** to compare the next 24 hours. Check gusts separately from the sustained wind. A dash means a reading is missing.
2. Open **Plan**. Set the duration to two hours and choose limits for temperature, gusts and precipitation. The planner looks for consecutive hours within those limits over the next two days.
3. Check the times in the location’s time zone. Open **Week** for a later date and expand the relevant daytime or nighttime period.
4. Check [Warnings](/docs/alerts-and-notifications/) separately. The planner only checks the limits you selected.

**Today** shows the peak hourly precipitation chance. Look at the hour next to that value before applying it to your plans.

For a saved place, scroll down in **Plan** to set one reminder for freezing temperatures, heat, gusts or precipitation. Choose a lead time of 1, 3, 6 or 12 hours. Optional quiet hours run from 10 PM to 7 AM at the place. Reminders need an open app and available forecast data. They pause if quiet hours are enabled and the time zone is unknown.

## Check for hazards along a route

Open **Hazard outlooks** and select **Flood**, **Winter**, **Fire** or **Tropical**. Read the validity period at the selected location. In **Flood**, check the river name before using a nearby gauge. The nearest gauge may be in another watershed. Tap the chart for a reading at a particular time.

For a broader comparison, choose **Forecast briefing**. Search for a U.S. city or ZIP code with **Find**, select a result and choose **Add to comparison**. Compare up to five places. Choose a Storm Prediction Center outlook day or **Compare HRRR runs here** for arrival windows. In live mode the local chart always shows the next 24 hours, even when you select Day 2 or Day 3.

## Follow one developing storm

Choose **Storm trends**. Check the distance and direction of the selected storm, then tap **Center map**. The nearest tracked storm may be hundreds of miles away.

NOAA ProbSevere trends describe how estimates of severe weather in the next hour have changed for that storm. A rise from 10% to 15% is five percentage points. The estimates follow the storm and cannot tell you whether it will reach a particular address. For motion relative to landmarks, use [Layers → Storm tracks](/docs/radar-and-analyst/#add-weather-layers).

## Compare the atmosphere around the storm

- **Storm environment** opens four linked maps of dew point, storm energy (CAPE), helicity and infrared imagery. Pin a location and compare each pane’s valid time. Blue-gray on the CAPE scale includes zero. **No data** means there is no sample. Return to **Forecast tools → Restore radar panes** to resume radar analysis.
- **Atmospheric profile** opens Point Sounding. Select HRRR or RRFS and a forecast hour. Read the run and valid times, compare temperature and wind through the profile, and check any nearby observation’s time and location. Open the parcel guide to see how the choice of starting air affects the energy estimates.

## See how much forecasts vary

Open **Ensembles & AI** and choose a variable, a model and an hour. Compare GEFS, IFS and AIFS at that same hour. The line marks the median and the shaded band covers the middle 80% of available members. The threshold percentage counts the share of available members meeting your cutoff. Check the member count before comparing models.

For example, set a temperature threshold and check whether the band crosses it. Save a case before the event, reopen it afterward and look for a matching station report. This lets you evaluate that particular forecast. Model skill takes many cases to assess.

For simulated radar over a wider region, switch to [National Overview → HRRR forecast](/docs/radar-and-analyst/#see-the-national-picture). Confirm the valid time when you switch between forecasts and radar observations.
