# WeatherWidget

A lightweight Windows weather app built with Rust. WeatherWidget keeps the
current temperature in the system tray, shows hourly columns on hover, and
opens a horizontal forecast board with hourly and daily forecasts. Weather
data comes from [Open-Meteo](https://open-meteo.com/); no API key is required.

<img width="1121" height="625" alt="image" src="https://github.com/user-attachments/assets/24a87ad1-3be7-4588-94e2-fcb16656e763" />

<img width="1118" height="632" alt="image" src="https://github.com/user-attachments/assets/f9bb0704-f906-4610-9e4a-a42c3c86e9e2" />


![WeatherWidget in dark theme](docs/images/weatherwidget-dark.png)

![WeatherWidget in light theme](docs/images/weatherwidget-light.png)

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

---

# WeatherWidget (Tiếng Việt)

WeatherWidget là ứng dụng thời tiết gọn nhẹ cho Windows, được viết bằng Rust.
Ứng dụng hiển thị nhiệt độ hiện tại ở khay hệ thống, hiện cột nhiệt độ theo
giờ khi di chuột vào biểu tượng, và mở bảng dự báo ngang gồm thời tiết hiện
tại, dự báo theo giờ và theo ngày. Dữ liệu thời tiết lấy từ
[Open-Meteo](https://open-meteo.com/), không cần API key.

## Tính năng

- Nhiệt độ hiện tại trong khay hệ thống Windows.
- Popup khi di chuột với các cột nhiệt độ theo giờ, đổi màu theo nhiệt độ.
  Giữ chuột trái trên biểu tượng khoảng nửa giây để popup ở lại; bấm ra ngoài
  hoặc nhấn Esc để đóng.
- Bảng chính ngang gồm thời tiết hiện tại, dự báo theo giờ, dự báo 10 ngày
  (lăn chuột hoặc kéo ngang để xem các ngày cuối), nhiệt độ cảm nhận, gió, chỉ số UV và độ ẩm.
- Lưu nhiều thành phố và chuyển nhanh bằng tên thành phố hoặc dấu mũi tên.
- Tìm thành phố và tùy chọn xác định vị trí Windows một lần.
- Giao diện tiếng Việt và tiếng Anh.
- Độ C và độ F.
- Giao diện Sáng, Tối và Theo Windows; viền bo góc bên ngoài theo màu accent
  của Windows.
- Bề mặt liquid glass mờ dùng hiệu ứng blur của Windows, có giao diện dự
  phòng dễ đọc nếu không tạo được backdrop.
- Hành vi cửa sổ Windows bình thường: bấm sang ứng dụng khác thì
  WeatherWidget bị đẩy ra sau nhưng không tự đóng; bấm biểu tượng trên
  taskbar hoặc khay hệ thống để đưa ứng dụng quay lại.
- Bộ nhớ đệm ngoại tuyến riêng cho từng thành phố, tự làm mới và tùy chọn
  khởi động cùng Windows.
- Cửa sổ Giới thiệu trong menu chuột phải của biểu tượng khay hệ thống.
- Kiểm tra bản mới và cập nhật từ GitHub Releases, có đối chiếu checksum.

## Biên dịch

Yêu cầu Windows và Rust toolchain.

```powershell
cargo build --release
.\target\release\weather_widget.exe
```

Trước khi biên dịch lại, hãy thoát WeatherWidget đang chạy từ menu chuột phải
của biểu tượng khay hệ thống. Windows không thể thay thế file exe đang chạy.

## Sử dụng lần đầu và cài đặt

Ở lần chạy đầu tiên, bấm chuột phải vào biểu tượng khay hệ thống và chọn
**Cài đặt...** để thêm thành phố hoặc dùng vị trí hiện tại. Cài đặt, bộ nhớ
đệm và nhật ký được lưu tại:

```text
%APPDATA%\WeatherWidget\
```

Bản cài mới không tự giả định thành phố. Vị trí chỉ được yêu cầu khi bạn bấm
**Dùng vị trí của tôi**; WeatherWidget không theo dõi vị trí liên tục. Khi
dùng nút này, tọa độ được gửi tới OpenStreetMap Nominatim để tìm tên thành
phố. Yêu cầu thời tiết gửi tọa độ đã lưu tới Open-Meteo.

Xem [`settings.example.toml`](settings.example.toml) để biết các tùy chọn.
Ứng dụng tự tải lại cài đặt trong lúc đang chạy.

## Cập nhật

Từ bản 0.1.2, WeatherWidget có thể tự cập nhật. Bản 0.1.1 chưa có tính năng
này nên cần thay file bằng tay một lần.

- **Kiểm tra:** ứng dụng tìm bản mới trên kho GitHub này không lâu sau khi khởi
  động, sau đó tối đa 24 giờ một lần. Nếu không có bản mới hoặc không kết nối
  được GitHub, ứng dụng không làm phiền bạn. Muốn tự kiểm tra, bấm chuột phải
  vào biểu tượng khay hệ thống và chọn **Kiểm tra cập nhật**, hoặc dùng nút
  trong cửa sổ **Giới thiệu**.
- **Bạn quyết định:** ứng dụng chỉ tải và cài khi bạn bấm **Cập nhật ngay**.
  Tải xong, nút **Khởi động lại** sẽ cài bản mới và mở lại ứng dụng.
  **Để sau** ẩn thông báo trên bảng thời tiết cho đến lần khởi động sau, còn
  **Xem bản phát hành** mở trang tải trên GitHub.
- **Checksum:** file tải về phải khớp mã SHA256 công bố cùng bản phát hành.
  Không có mã khớp thì ứng dụng không cài.
- **Thư mục ứng dụng:** chỉ `weather_widget.exe` trong thư mục đang chạy được
  thay. Cài đặt và bộ nhớ đệm giữ nguyên. Thư mục này phải cho phép ghi; ứng
  dụng không bao giờ xin quyền quản trị.
- **Nếu không tự cập nhật được:** tải file ZIP từ
  [trang phát hành](https://github.com/Nanichoke/WeatherWidget/releases), thoát
  ứng dụng rồi thay `weather_widget.exe`.

## Tác giả và giấy phép

Tác giả: **Quoc (Nanichoke)** — <https://github.com/Nanichoke>

WeatherWidget được phát hành theo [giấy phép MIT](LICENSE). Font Lato đi kèm
được phân phối theo SIL Open Font License; xem
[`assets/OFL.txt`](assets/OFL.txt).
