# VoxelCraft RS

Một **engine game voxel viết hoàn toàn bằng Rust** — code gốc 100%, texture
tự sinh bằng code, **không dùng bất kỳ code hay tài nguyên nào của Mojang**.
Game lấy cảm hứng từ thể loại sandbox khối vuông (đào/đặt khối, thế giới vô
hạn) nhưng được xây mới từ đầu với mục tiêu duy nhất: **hiệu năng tối đa để
máy yếu cũng chơi được**.

> Đây là bản **core engine v1** — phần lõi hiệu năng (sinh địa hình, meshing,
> render, vật lý) đã hoàn chỉnh và đo được bằng benchmark. Nó **chưa** phải
> bản sao đầy đủ tính năng của Minecraft (chưa có mob, redstone, multiplayer,
> lưu thế giới ra đĩa...). Xem thêm mục "Phạm vi thật" ở cuối.

## Chạy game

```bash
cargo run --release
```

- Click chuột vào cửa sổ để khoá con trỏ và bắt đầu chơi.
- Benchmark không cần màn hình/GPU (chạy được trên server):

```bash
cargo run --release -- --bench 512   # sinh + mesh 512 chunk rồi in số liệu
```

## Điều khiển

| Phím | Hành động |
| --- | --- |
| Chuột | Nhìn xung quanh (sau khi click để khoá con trỏ) |
| W / A / S / D | Di chuyển |
| Space | Nhảy |
| Chuột trái | Đào khối |
| Chuột phải | Đặt khối |
| 1 … 9, 0 | Chọn khối trong hotbar |
| Esc | Thả con trỏ chuột |

Hotbar gồm 10 khối gốc của engine: cỏ, đất, đá, cát, gỗ thân cây, lá,
ván gỗ, kính, khối phát sáng, tuyết.

## Kiến trúc & các tối ưu hiệu năng

Đây là phần "tối ưu tới giới hạn" — từng quyết định đều nhằm giảm CPU, GPU
và RAM để máy yếu vẫn chạy mượt:

1. **Chunk 16×64×16, dữ liệu phẳng** — mỗi chunk là một mảng byte phẳng
   16 KiB (`Box<[u8; 16384]>`), không cấp phát lặt vặt, thân thiện cache.
2. **Face culling** — mặt khối chỉ được vẽ khi khối kề bên không che được
   nó; mặt giữa hai khối kính giống nhau cũng bị loại.
3. **Greedy meshing** — sau culling, các mặt cùng loại trên cùng một mặt
   phẳng được gộp thành hình chữ nhật lớn nhất có thể. Một chunk đá đặc
   16×64×16 giảm từ **4.608 mặt → 6 quad**. Toàn bản đồ đo thực tế giảm
   **~82% số mặt** (xem benchmark bên dưới). Texture vẫn lặp đúng nhờ shader
   dùng `fract(uv)` trên toạ độ tính theo đơn vị ô.
4. **Frustum culling** — chunk nào nằm ngoài hình chóp nhìn của camera thì
   không gửi lệnh vẽ.
5. **Đa luồng bằng rayon** — sinh địa hình và meshing chạy song song trên
   mọi nhân CPU; khi chơi, mỗi frame chỉ nạp tối đa 4 chunk gần nhất còn
   thiếu nên frame không bao giờ bị khựng vì sinh thế giới.
6. **Texture atlas tự sinh bằng code** — toàn bộ texture 16×16 được vẽ bằng
   thuật toán lúc khởi động (không file ảnh, không tải tài nguyên), đóng
   trong 1 atlas 64×64 duy nhất → cả thế giới chỉ cần **1 texture bind** và
   các chunk dùng chung 1 pipeline.
7. **Ánh sáng nướng sẵn (baked shading)** — độ sáng cố định theo hướng mặt
   được ghi thẳng vào đỉnh; không tốn chi phí chiếu sáng động.
8. **Vật lý AABB rẻ** — va chạm xử lý từng trục X/Y/Z riêng biệt, chỉ kiểm
   tra các khối trong hộp bao của người chơi.
9. **Raycast DDA (Amanatides & Woo)** — tia đào/đặt khối duyệt lưới voxel
   theo từng ô, không kiểm tra thừa.
10. **Địa hình value-noise viết tay** — fBm 4 octave từ hash nguyên xác
    định (deterministic), không phụ thuộc crate noise ngoài.
11. **Profile release cực đoan** trong `Cargo.toml`:
    - `opt-level = 3`: bật mọi tối ưu LLVM (tương đương -O3).
    - `lto = "thin"`: tối ưu lúc liên kết xuyên crate.
    - `codegen-units = 1`: biên dịch cả crate thành 1 đơn vị → inline tốt
      hơn (đổi lại biên dịch chậm hơn).
    - `panic = "abort"`: bỏ bảng unwind → binary nhỏ và nhanh hơn một chút.
    - `strip = true`: bỏ debug symbol. Binary release cuối nặng **~6,7 MB**.

## Benchmark (đo thật trên máy ảo cấu hình yếu)

Máy đo: VM Linux ~1,5 vCPU, ~6 GB RAM, không GPU — cố tình đo trên máy yếu
để số liệu có ý nghĩa. Lệnh: `./voxelcraft-rs --bench <số chunk>`
(sinh địa hình + greedy meshing, đa luồng rayon):

**512 chunk:**

```
terrain generation: 0.015 s
greedy meshing:     1.375 s
total:              1.390 s
throughput:         368.5 chunks/sec (gen+mesh)
faces after culling (naive): 399792
quads after greedy meshing:  70366
greedy reduction:   82.4% fewer faces
approx memory/chunk: 43870 bytes (16384 block data + 27486 mesh)
```

**2048 chunk:** tổng 5,877 s — 348,5 chunk/giây; 1.473.870 mặt sau culling
→ 262.994 quad sau greedy meshing (−82,2%); ~42.067 byte/chunk.

Hiểu đơn giản: cả một vùng 512 chunk (128×128 khối mặt đất) được dựng xong
trong ~1,4 giây ngay trên máy yếu, và mỗi chunk chỉ tốn ~44 KB RAM — vùng
nhìn 13×13 chunk khi chơi chỉ tốn khoảng **7 MB** cho dữ liệu thế giới + mesh.

## Kiểm thử

```bash
cargo test        # 13 unit test: meshing, raycast, vật lý, texture, địa hình
cargo build --release
```

## Nguồn tham khảo

VoxelCraft RS là code gốc, nhưng xin ghi nhận hệ sinh thái Minecraft-bằng-Rust
đã truyền cảm hứng về kỹ thuật: **FerrumC**, **Pumpkin** và **Valence**
(các dự án máy chủ Minecraft viết bằng Rust). Dự án này không sao chép code
từ các dự án đó (lưu ý Pumpkin dùng giấy phép GPL-3.0) và không liên quan
tới Mojang/Microsoft.

## Phạm vi thật (nói thẳng)

- ✅ Có: thế giới vô hạn theo chunk, địa hình đồi/cát/tuyết/cây, render wgpu
  có frustum culling + greedy meshing, vật lý trọng lực/nhảy/va chạm, đào
  đặt khối, hotbar 10 khối, benchmark headless.
- ❌ Chưa có: mob/AI, âm thanh, multiplayer, lưu/tải thế giới, nước/lava,
  chu kỳ ngày đêm, crafting. Đây là những hướng phát triển tiếp theo nếu cần.

## Giấy phép

MIT — xem file `LICENSE`.
