# WeatherWidget

A lightweight Windows weather app built with Rust. WeatherWidget keeps the
current temperature in the system tray, shows hourly columns on hover, and
opens a horizontal forecast board. The board comes in two styles: **Circle**, a
ring of five icons in a landscape that follows the weather and the time of day in
your city, and **Classic**, with plain forecast columns. Weather data comes from
[Open-Meteo](https://open-meteo.com/); no API key is required.

The Classic board in the dark and light themes:

![Classic board in dark theme](docs/images/weatherwidget-dark.png)

![Classic board in light theme](docs/images/weatherwidget-light.png)

## Download

Get `WeatherWidget-v<version>-windows.zip` from the
[releases page](https://github.com/Nanichoke/WeatherWidget/releases), unpack it
into a folder of your own and run `weather_widget.exe`. There is no installer.
The `.sha256` file beside it holds the checksum of the ZIP; the built-in updater
needs it, and you can use it to check a download by hand.

## The Circle board

One large ring in the middle of a landscape of pine hills, with the current
weather in its centre and humidity, UV index, wind and chance of rain beside it.
Click anywhere in one of its five sectors to open the panel:

| Sector | Icon | Panel |
| --- | --- | --- |
| Top | Round brass clock | **Hourly** forecast |
| Upper right | Calendar with a red head | **Daily** forecast, 10 days |
| Lower right | Folded map with a pin | **Cities**: search, add, choose and remove cities, or use your location |
| Lower left | Brass compass | **Wind & UV** |
| Upper left | Backpack and wrench | **Settings** |

The ring then makes room for the icon you chose and its panel, and comes back
when you close the panel.

- **Sun and moon** follow the local time, sunrise and sunset of the selected
  city, and so do the sky and the stars.
- **Snow:** when the air there is at 15 °C (59 °F) or colder, snow lies on the
  landscape and the ring, and flakes fall. If it is raining, the rain stays and
  only some snow lies on the ground. This is only a picture: the condition and
  the numbers are always the real ones.
- **Another city:** the landscape fades into the new one while the snow keeps
  falling. If animations are turned off in Windows, the picture changes at once
  and stands still.
- **Refresh button:** point at it to see how old the data is.

Changes in the Cities panel are saved at once; those in the Settings panel when
you click **Save**. To use the other board, choose **Classic** under **Main board
style** in Settings.

## Features

- Current temperature in the Windows system tray.
- Hover popup with hourly temperature columns coloured by temperature. Hold
  the left button on the tray icon for half a second to keep it open; close it
  with a click elsewhere or Esc.
- Two styles of the main board, Circle and Classic, both with current
  conditions, hourly forecast, 10-day forecast (scroll or drag sideways for the
  last days), feels-like temperature, wind, UV index, and humidity.
- Resizable board: drag its edges or corners, or use the maximize button to
  fill the screen except the taskbar. Its size and position are remembered
  (`window.toml` in the settings folder).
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

On first launch, click the tray icon to open the board, then click the map
(**Cities**) to add a city or use your current location.

With the Classic board, click the gear instead. Settings slide in at the right of
the same window, with the search and your saved cities; nothing is kept until you
click **Save**. Close them with the gear, the **×** or Esc. **Settings...** in the
right-click menu of the tray icon opens the board with its Settings in both styles.

Settings, cache, and log files are stored under:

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

**Coming from an older version:** your cities and settings are kept. If you never
chose a style of the board, or used the Campsite, which is no longer part of the
app, the board opens as **Circle**. For the forecast columns, click the backpack
(**Settings**), choose **Classic** and click **Save**.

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
giờ khi di chuột vào biểu tượng, và mở bảng dự báo ngang. Bảng có hai kiểu:
**Vòng tròn** với năm biểu tượng giữa phong cảnh thay đổi theo thời tiết và giờ
trong ngày ở thành phố của bạn, và **Cổ điển** với các cột dự báo đơn giản. Dữ
liệu thời tiết lấy từ
[Open-Meteo](https://open-meteo.com/), không cần API key.

## Tải về

Tải `WeatherWidget-v<phiên bản>-windows.zip` từ
[trang phát hành](https://github.com/Nanichoke/WeatherWidget/releases), giải nén
vào một thư mục của bạn rồi chạy `weather_widget.exe`. Không có bộ cài đặt. File
`.sha256` đi kèm chứa mã kiểm tra của file ZIP; tính năng tự cập nhật cần file
này, và bạn có thể dùng nó để tự kiểm tra bản tải về.

## Bảng Vòng tròn

Một vòng tròn lớn giữa phong cảnh đồi thông. Thời tiết hiện tại nằm ở tâm; độ ẩm,
chỉ số UV, gió và khả năng mưa nằm hai bên. Bấm vào bất kỳ chỗ nào trong một ô để
mở bảng thông tin:

| Ô | Biểu tượng | Bảng thông tin |
| --- | --- | --- |
| Trên cùng | Đồng hồ tròn bằng đồng | Dự báo **Theo giờ** |
| Phía trên bên phải | Tờ lịch đầu đỏ | Dự báo **Theo ngày**, 10 ngày |
| Phía dưới bên phải | Bản đồ gấp có ghim | **Thành phố**: tìm, thêm, chọn, xóa thành phố hoặc dùng vị trí của bạn |
| Phía dưới bên trái | La bàn đồng | **Gió & UV** |
| Phía trên bên trái | Ba lô và cờ lê | **Cài đặt** |

Khi đó vòng tròn nhường chỗ cho biểu tượng bạn chọn và bảng của nó, rồi trở lại
khi bạn đóng bảng.

- **Mặt trời và mặt trăng** đi theo giờ địa phương, giờ mọc và giờ lặn của thành
  phố đang chọn; bầu trời và sao cũng vậy.
- **Tuyết:** khi nhiệt độ thực ở đó từ 15 °C (59 °F) trở xuống, phong cảnh và vành
  tròn phủ tuyết, bông tuyết rơi. Nếu trời đang mưa thì vẫn là mưa, chỉ có ít tuyết
  trên mặt đất. Đây chỉ là hình ảnh: tình trạng thời tiết và các con số luôn là số
  liệu thật.
- **Đổi thành phố:** phong cảnh chuyển dần sang cảnh mới, còn tuyết vẫn rơi tiếp.
  Nếu Windows tắt hiệu ứng chuyển động, hình đổi ngay và đứng yên.
- **Nút làm mới:** đưa chuột tới để xem dữ liệu được cập nhật lúc nào.

Thay đổi trong bảng Thành phố được lưu ngay; trong bảng Cài đặt thì khi bạn bấm
**Lưu**. Muốn dùng bảng kia, chọn **Cổ điển** ở mục **Kiểu bảng chính** trong Cài
đặt.

## Tính năng

- Nhiệt độ hiện tại trong khay hệ thống Windows.
- Popup khi di chuột với các cột nhiệt độ theo giờ, đổi màu theo nhiệt độ.
  Giữ chuột trái trên biểu tượng khoảng nửa giây để popup ở lại; bấm ra ngoài
  hoặc nhấn Esc để đóng.
- Hai kiểu bảng chính, Vòng tròn và Cổ điển, đều có thời tiết hiện tại, dự báo
  theo giờ, dự báo 10 ngày (lăn chuột hoặc kéo ngang để xem các ngày cuối), nhiệt
  độ cảm nhận, gió, chỉ số UV và độ ẩm.
- Bảng đổi cỡ được: kéo cạnh hoặc góc, hoặc dùng nút phóng to để phủ kín màn
  hình, trừ thanh taskbar. Cỡ và vị trí được ghi nhớ (`window.toml` trong thư mục cài đặt).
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

Ở lần chạy đầu tiên, bấm biểu tượng khay hệ thống để mở bảng, rồi bấm tấm
bản đồ (**Thành phố**) để thêm thành phố hoặc dùng vị trí hiện tại.

Với bảng Cổ điển, bấm nút bánh răng. Cài đặt trượt ra ở bên phải ngay trong cửa sổ
đó, có cả ô tìm kiếm và các thành phố đã lưu; thay đổi chỉ được giữ khi bạn bấm
**Lưu**. Đóng bằng nút bánh răng, nút **×** hoặc Esc. Mục **Cài đặt...** trong menu
chuột phải của biểu tượng khay mở bảng kèm Cài đặt ở cả hai kiểu.

Cài đặt, bộ nhớ đệm và nhật ký được lưu tại:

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

**Đang dùng bản cũ hơn:** thành phố và cài đặt được giữ nguyên. Nếu bạn chưa từng
chọn kiểu bảng, hoặc đang dùng kiểu Cắm trại nay không còn trong ứng dụng, bảng mở
ra ở kiểu **Vòng tròn**. Muốn xem các cột dự báo, bấm ba lô (**Cài đặt**), chọn
**Cổ điển** rồi bấm **Lưu**.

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
