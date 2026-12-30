# WxTools radar color tables

[SOURCES.md](SOURCES.md) lists the 369 distinct radar tables included from the [WxTools radar catalog](https://www.wxtools.org/home). It identifies 40 existing tables reused from HookEcho. The other 329 appear in [catalog.txt](catalog.txt). Each record starts with `@@ `, the product code, a tab, the display name and a newline. The remaining lines contain GRLevelX palette text. Keep names stable because they identify saved selections.

The seven station products and three derived products have 359 applicable tables. The remaining ten are available to preview and download for NROT and PTDS. HookEcho has no matching numeric grids for those two products. The catalog combines two identical NWS Grand Rapids 2021 CC listings. [Weathermod Bulgaria](https://www.wxtools.org/reflectivity/weathermod-bulgaria) supplied only a product header. The [newer RadarScope reflectivity file](https://www.wxtools.org/files/reflectivity/RadarScope1.pal) is marked for WDT use only and is excluded. HookEcho retains its previous version. Source links and attribution do not establish a blanket redistribution license.

Whitespace is normalized. A trailing apostrophe in a Detroit color value was removed and a bare author credit was commented. For knot and mph velocity and spectrum width tables missing a conversion or declaring unit scale, the catalog supplies 1.9426 or 2.23694 respectively. Other authored scales remain intact. Hail tables convert to mm, echo tops to km and vertically integrated liquid to kg/m². The display converts the Level III and local echo-top ranges from kft before sampling.

## Original selection

The original reflectivity and velocity tables are the first ten entries in the **Most loved** sort on the
[Base Reflectivity](https://www.wxtools.org/reflectivity) and
[Velocity](https://www.wxtools.org/velocity) pages, as listed on December 9, 2026.
The files retain the authors’ color stops and credits. Some files use normalized whitespace.

## Source checks

On December 16, 2026, we checked all 837 color entries in the 50 bundled tables.
We compared 41 files with WxTools downloads, including the original
[SparkRadar Concept 1](https://www.wxtools.org/files/reflectivity/SparkRadar-concept1.pal).
For RadarScope we kept the 14-stop edition imported in `56ad4faf`.
We compared the eight remaining tables with their first revisions in HookEcho.

The [SRRadarLoopsSRV source](https://www.wxtools.org/files/srradarloopssrv-bv.pal)
labels its velocity stops in mph. We corrected the old knots label and retained
the original scale of 2.237. The palette files supply the colors and alpha values.
The viewer applies the selected threshold and opacity separately.

## Base Reflectivity

- [Ben's BR](https://www.wxtools.org/reflectivity/bens-br)
- [RadarScope](https://www.wxtools.org/reflectivity/radarscope)
- [SparkRadar](https://www.wxtools.org/reflectivity/sparkradar)
- [DOW](https://www.wxtools.org/reflectivity/dow)
- [Apoc's BR](https://www.wxtools.org/reflectivity/apocs-br)
- [GR2Analyst](https://www.wxtools.org/reflectivity/gr2analyst)
- [Viper HD](https://www.wxtools.org/reflectivity/viper-hd)
- [Custom Baron](https://www.wxtools.org/reflectivity/custom-baron)
- [Classic GRLevelX](https://www.wxtools.org/reflectivity/classic-grlevelx)
- [AgustBr](https://www.wxtools.org/reflectivity/agustbrv1)

## Velocity

- [SamBV](https://www.wxtools.org/velocity/sambv)
- [KWTV News 9](https://www.wxtools.org/velocity/kwtv-news-9-bv)
- [VORTEX](https://www.wxtools.org/velocity/vortex)
- [Baron Max Velocity](https://www.wxtools.org/velocity/baron-max-velocity)
- [SRRadarLoopsSRV](https://www.wxtools.org/velocity/srradarloopssrv)
- [SatSquatch](https://www.wxtools.org/velocity/satsquatch)
- [Russian Velocity](https://www.wxtools.org/velocity/russian-velocity)
- [RadarOmega BV](https://www.wxtools.org/velocity/radaromega-bv)
- [NWS BV](https://www.wxtools.org/velocity/nws-bv)
- [NWS Birmingham](https://www.wxtools.org/velocity/nws-birmingham)

The CC and ZDR lists below follow **Most loved** on December 14, 2026.
The files retain the original color stops and credits. Only whitespace and
line endings have been normalized. NWS St. Louis CC uses the identical table
already bundled as [RHO.pal](../RHO.pal).

## [Correlation coefficient](https://www.wxtools.org/correlation-coefficient)

1. [Russian CC](https://www.wxtools.org/correlation-coefficient/russian-cc)
2. [NWS St. Louis CC](https://www.wxtools.org/correlation-coefficient/nws-st-louis-cc)
3. [AWIPS RHO CC](https://www.wxtools.org/correlation-coefficient/awips-rho-cc)
4. [WKRN Nashville](https://www.wxtools.org/correlation-coefficient/wkrn-nashville)
5. [tiv2guy](https://www.wxtools.org/correlation-coefficient/tiv2guy)
6. [Thomas Kauzlarich](https://www.wxtools.org/correlation-coefficient/thomas-kauzlarich)
7. [Stony Brook University](https://www.wxtools.org/correlation-coefficient/stony-brook-university)
8. [Rose](https://www.wxtools.org/correlation-coefficient/rose)
9. [RWB](https://www.wxtools.org/correlation-coefficient/rwb)
10. [Pink](https://www.wxtools.org/correlation-coefficient/pink)

## [Differential reflectivity](https://www.wxtools.org/zdr)

1. [WDT CU ZDR](https://www.wxtools.org/zdr/wdt-cu-zdr)
2. [ROC ZDR MOD](https://www.wxtools.org/zdr/roc-zdr-mod)
3. [CustomZDR](https://www.wxtools.org/zdr/customzdr)
4. [CMRmap](https://www.wxtools.org/zdr/cmrmap)
5. [samZDR](https://www.wxtools.org/zdr/samzdr)
6. [Russian](https://www.wxtools.org/zdr/russian)
7. [GR2Analyst](https://www.wxtools.org/zdr/gr2analyst)
8. [Stony Brook University](https://www.wxtools.org/zdr/stony-brook-university)
9. [NWS Omaha](https://www.wxtools.org/zdr/nws-omaha)
10. [NWS Grand Rapids](https://www.wxtools.org/zdr/nws-grand-rapids)
