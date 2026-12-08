# VoxelCraft — Open-World Voxel Sandbox

Một tựa game sandbox thế giới mở dạng voxel chạy trên trình duyệt, lấy cảm hứng từ thể loại
game khối vuông: địa hình tạo theo thủ tục (procedural) vô hạn theo chunk, đào/đặt khối,
vật lý người chơi góc nhìn thứ nhất, chu kỳ ngày/đêm và cây cối.

> **Lưu ý bản quyền:** Đây là dự án gốc viết từ đầu. Game **không** sử dụng code, texture,
> âm thanh, model hay tài sản nào của Minecraft/Mojang/Microsoft, và không sao chép 1:1
> đồ hoạ hay nội dung có bản quyền của Minecraft. Các cơ chế quen thuộc của thể loại voxel
> (khối, chunk, trọng lực, va chạm AABB, raycast đào/đặt) được tự triển khai lại.

## Cách chơi

Mở `index.html` qua một static server:

```bash
npx serve .
# hoặc
python3 -m http.server 8000
```

Rồi vào `http://localhost:8000`, bấm vào màn hình để khoá chuột.

| Phím | Hành động |
|---|---|
| WASD | Di chuyển |
| Chuột | Nhìn xung quanh |
| Space | Nhảy (giữ khi ở dưới nước để bơi lên) |
| Shift | Chạy nhanh |
| Chuột trái | Đào khối |
| Chuột phải | Đặt khối |
| 1–9 / lăn chuột | Chọn khối trong hotbar |
| F | Bay / đi bộ (chế độ sáng tạo) |
| Esc | Thả chuột |

## Tính năng

- **Thế giới vô hạn theo chiều ngang:** chunk 16×16 được sinh/xoá quanh người chơi khi di
  chuyển, địa hình bằng value-noise fBm nhiều octave — đồi, hồ, bãi cát.
- **Khối:** cỏ, đất, đá, cát, gỗ, lá, ván gỗ, kính, gạch, nước (bán trong, không va chạm đặc).
- **Cây** sinh theo xác suất xác định theo seed.
- **Vật lý:** trọng lực, nhảy, va chạm AABB với voxel theo từng trục, bơi trong nước.
- **Tương tác:** raycast voxel (thuật toán DDA) đào/đặt khối, highlight khối đang ngắm,
  sửa chunk kề khi đào ở biên.
- **Ánh sáng & bầu trời:** mặt trời quay theo chu kỳ ngày/đêm, sương mù theo khoảng nhìn,
  mây phẳng trôi.
- **Lưu thế giới:** các khối người chơi sửa được lưu vào `localStorage`.
- **Seed cố định mặc định**, đổi qua tham số `?seed=1234` trên URL.

## Cấu trúc

```
index.html      # HUD, hotbar, màn hình bắt đầu
src/main.js     # Toàn bộ engine: noise, world/chunk, mesh, physics, input
```

## Công nghệ

[Three.js](https://threejs.org/) qua CDN (import map), JavaScript thuần — không cần build.

## Giấy phép

MIT — xem file LICENSE.
