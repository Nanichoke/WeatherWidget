# WeatherWidget

A lightweight Windows weather app built with Rust. WeatherWidget keeps the
current temperature in the system tray, shows hourly columns on hover, and
opens a horizontal forecast board with hourly and daily forecasts. Weather
data comes from [Open-Meteo](https://open-meteo.com/); no API key is required.

<img width="1121" height="625" alt="image" src="https://github.com/user-attachments/assets/24a87ad1-3be7-4588-94e2-fcb16656e763" />

<img width="1118" height="632" alt="image" src="https://github.com/user-attachments/assets/f9bb0704-f906-4610-9e4a-a42c3c86e9e2" />


![WeatherWidget in dark theme](docs/images/weatherwidget-dark.png)

![WeatherWidget in light theme](docs/images/weatherwidget-light.png)

<img width="596" height="280" alt="image" src="https://github.com/user-attachments/assets/cc6431d6-140e-4e29-950f-d750096a1506" />


## Download

Download the latest portable Windows build from the [Releases page](https://github.com/Nanichoke/WeatherWidget/releases).

Extract the ZIP file and run `weather_widget.exe`. No installation is required.

## Features

- Current temperature in the Windows system tray.
- Hover popup with hourly temperature columns coloured by temperature. Hold
  the left button on the tray icon for half a second to keep it open; close it
  with a click elsewhere or Esc.
- Horizontal main board with current conditions, hourly forecast, 10-day
  forecast (scroll or drag sideways for the last days), feels-like temperature, wind, UV index, and humidity.
- Several saved cities, with quick switching from the city name or chevron.
- City search and optional one-time Windows location detection.
- Vietnamese and English interface.
- Celsius and Fahrenheit.
- Light, Dark, and System appearance, with a rounded outer rim that follows
  the Windows accent colour.
- Frosted liquid-glass surfaces using a Windows composition backdrop blur,
  with a readable fallback if backdrop creation fails.
- Normal Windows window behaviour: clicking another app pushes WeatherWidget
  behind it without closing it; the taskbar or tray icon brings it back.
- Per-city offline cache, automatic refresh, and optional Start with Windows.
- About window from the tray icon's right-click menu.
- Update check with one-click, checksum-verified updates from GitHub Releases.

## Build

Requires Windows and the Rust toolchain.

```powershell
cargo build --release
.\target\release\weather_widget.exe
```

Before rebuilding, exit the running WeatherWidget from the tray icon's
right-click menu. Windows cannot replace an executable that is still running.

## First use and settings

On first launch, right-click the tray icon and choose **Settings...** to add
a city or use your current location. Settings, cache, and log files are stored
under:

```text
%APPDATA%\WeatherWidget\
```

No city is assumed for a new installation. Location is requested only when
you click **Use my location**; WeatherWidget does not continuously track it.
When that button is used, coordinates are sent to OpenStreetMap Nominatim to
find the city name. Weather requests send the saved coordinates to
Open-Meteo.

See [`settings.example.toml`](settings.example.toml) for the available
settings. The app reloads settings automatically while it is running.

## Updates

WeatherWidget 0.1.2 and later can update itself. Version 0.1.1 has no updater,
so replace that one by hand once.

- **Checking:** the app looks for a new release on this GitHub repository
  shortly after it starts and then at most once every 24 hours. If there is
  nothing new, or GitHub cannot be reached, it stays quiet. To check yourself,
  right-click the tray icon and choose **Check for updates**, or use the button
  in **About**.
- **You decide:** nothing is downloaded or installed until you click
  **Update now**. When the download is ready, **Restart now** installs it and
  reopens the app. **Later** hides the notice on the weather board until the
  app is restarted, and **View release** opens the release page.
- **Checksum:** the download must match the SHA256 checksum published with the
  release. Without a matching checksum, nothing is installed.
- **Your folder:** only `weather_widget.exe` is replaced, in the folder it runs
  from. Settings and cache are not changed. That folder must be writable; the
  app never asks for administrator rights.
- **If it cannot update itself:** download the ZIP from the
  [releases page](https://github.com/Nanichoke/WeatherWidget/releases), exit
  the app, and replace `weather_widget.exe`.

## Author and licence

Created by **Quoc (Nanichoke)** — <https://github.com/Nanichoke>

WeatherWidget is released under the [MIT licence](LICENSE). The bundled Lato
font is distributed under the SIL Open Font License; see
[`assets/OFL.txt`](assets/OFL.txt).

