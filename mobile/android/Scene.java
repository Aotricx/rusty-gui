package org.rustygui.gallery;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.util.LruCache;
import android.util.SparseArray;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

/** Streams the Rust display list to HWUI. Rectangles and clips are in logical dp. */
final class Scene {
    private static final int HEADER = 96;
    private final Paint shape = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint hole = new Paint(Paint.ANTI_ALIAS_FLAG);
    { hole.setXfermode(new android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.DST_OUT)); }
    private final Paint bitmap = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final Paint letters = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);
    private final Paint.FontMetrics metrics = new Paint.FontMetrics();
    private final RectF box = new RectF(), dest = new RectF(), clip = new RectF();
    private final Path path = new Path();
    private final float[] corners = new float[8];
    private final LruCache<Integer, Bitmap> textures = new LruCache<Integer, Bitmap>(16 << 20) {
        @Override protected int sizeOf(Integer id, Bitmap image) { return image.getAllocationByteCount(); }
    };
    // Reuse text for stable commands between frames, comparing the original UTF-8 bytes.
    private final SparseArray<Label> labels = new SparseArray<>();
    private static final class Label {
        byte[] utf8;
        String value;

        String read(ByteBuffer data, int offset, int length) {
            if (utf8 != null && length == utf8.length) {
                int i = 0;
                while (i < length && utf8[i] == data.get(offset + i)) i++;
                if (i == length) return value;
            }
            utf8 = new byte[length];
            data.position(offset);
            data.get(utf8);
            value = new String(utf8, StandardCharsets.UTF_8);
            return value;
        }
    }

    void clear() {
        textures.evictAll();
        labels.clear();
    }

    private void round(ByteBuffer data, int pos, float inset) {
        for (int i = 0; i < 4; i++) {
            corners[2*i] = corners[2*i+1] = Math.max(0, data.getFloat(pos + 40 + i*4) - inset);
        }
        path.rewind();
        path.addRoundRect(box, corners, Path.Direction.CW);
    }

    private void quad(Canvas canvas, ByteBuffer data, int pos, float inset) {
        float r = data.getFloat(pos + 40);
        if (r == data.getFloat(pos + 44) && r == data.getFloat(pos + 48)
                && r == data.getFloat(pos + 52)) {
            r = Math.max(0, r - inset);
            if (r == 0) canvas.drawRect(box, shape);
            else canvas.drawRoundRect(box, r, r, shape);
        } else {
            round(data, pos, inset);
            canvas.drawPath(path, shape);
        }
    }

    private Bitmap image(ByteBuffer data, int pos, int length) {
        int id = Math.round(data.getFloat(pos + 84));
        Bitmap image = id == 0 ? null : textures.get(id);
        if (image != null) return image;
        int w = data.getInt(pos + 88), h = data.getInt(pos + 92);
        long count = (long) w * h;
        if (w <= 0 || h <= 0 || count > (64L << 20)) return null;
        boolean inline = length > HEADER;
        if (inline ? count > (length - HEADER)/4 : id == 0) return null;
        image = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
        if (!Native.upload(image, id, inline ? data : null, pos + HEADER)) return null;
        if (id != 0) textures.put(id, image);
        return image;
    }

    /** Where the pictures of films belong in the frame that is about to be drawn. */
    SparseArray<RectF> holes() {
        SparseArray<RectF> all = new SparseArray<>();
        ByteBuffer data = Native.commands().order(ByteOrder.LITTLE_ENDIAN);
        for (int pos = 4, length; pos <= data.limit() - HEADER; pos += length) {
            length = data.getInt(pos + 4);
            if (length < HEADER) break;
            if (data.getInt(pos) != 8) continue;
            float x = data.getFloat(pos + 64), y = data.getFloat(pos + 68);
            all.put(data.getInt(pos + 88), new RectF(x, y, x + data.getFloat(pos + 72), y + data.getFloat(pos + 76)));
        }
        return all;
    }

    int draw(Canvas canvas, float density) {
        ByteBuffer data = Native.commands().order(ByteOrder.LITTLE_ENDIAN);
        if (data.limit() < 4) return Color.TRANSPARENT;
        int background = data.getInt(0);
        // An opaque full-screen first quad owns the background, including theme changes.
        boolean opaque = data.limit() >= 4 + HEADER && data.getInt(4) == 1
            && Color.alpha(data.getInt(60)) == 255 && data.getFloat(28) == 0
            && data.getFloat(32) == 0 && data.getFloat(12) == 0 && data.getFloat(16) == 0
            && Math.round(Math.min(data.getFloat(20), data.getFloat(36))) >= Math.round(canvas.getWidth()/density)
            && Math.round(Math.min(data.getFloat(24), data.getFloat(40))) >= Math.round(canvas.getHeight()/density)
            && data.getFloat(44) == 0 && data.getFloat(48) == 0 && data.getFloat(52) == 0 && data.getFloat(56) == 0;
        if (opaque) background = data.getInt(60);
        canvas.drawColor(background);
        int base = canvas.save();
        canvas.scale(density, density);
        clip.setEmpty();
        int textIndex = 0;
        for (int pos = 4, length; pos <= data.limit() - HEADER; pos += length) {
            length = data.getInt(pos + 4);
            if (length < HEADER || length > data.limit() - pos) break;
            float left = data.getFloat(pos + 8), top = data.getFloat(pos + 12);
            float right = left + data.getFloat(pos + 16), bottom = top + data.getFloat(pos + 20);
            if (right <= left || bottom <= top) continue;
            if (left != clip.left || top != clip.top || right != clip.right || bottom != clip.bottom) {
                canvas.restoreToCount(base + 1);
                canvas.save();
                clip.set(left, top, right, bottom);
                canvas.clipRect(clip);
            }
            float x = data.getFloat(pos + 24), y = data.getFloat(pos + 28);
            float w = data.getFloat(pos + 32), h = data.getFloat(pos + 36);
            box.set(x, y, x + w, y + h);
            int color = data.getInt(pos + 56);
            float a = data.getFloat(pos + 64), b = data.getFloat(pos + 68);
            shape.setColor(color);
            shape.setStyle(Paint.Style.FILL);
            switch (data.getInt(pos)) {
                case 1:
                    if (Color.alpha(color) > 0 && !(opaque && pos == 4)) {
                        quad(canvas, data, pos, 0);
                    }
                    int border = data.getInt(pos + 60);
                    if (a > 0 && Color.alpha(border) > 0) {
                        shape.setStyle(Paint.Style.STROKE);
                        shape.setColor(border);
                        shape.setStrokeWidth(a);
                        box.inset(a/2, a/2);
                        quad(canvas, data, pos, a/2);
                    }
                    break;
                case 2:
                    float spread = data.getFloat(pos + 76);
                    round(data, pos, 0);
                    canvas.save();
                    canvas.clipOutPath(path);
                    box.inset(-spread, -spread);
                    round(data, pos, -spread);
                    // Shadow radii are device pixels even on a scaled Canvas.
                    shape.setShadowLayer(data.getFloat(pos + 72)*density, a*density, b*density, color);
                    canvas.drawPath(path, shape);
                    shape.clearShadowLayer();
                    canvas.restore();
                    break;
                case 3:
                    int size = data.getInt(pos + 88);
                    if (size <= 0 || size > length - HEADER) break;
                    Label label = labels.get(textIndex);
                    if (label == null) {
                        label = new Label();
                        labels.append(textIndex, label);
                    }
                    textIndex++;
                    letters.setColor(color);
                    Native.font(letters, a, Math.round(b));
                    letters.getFontMetrics(metrics);
                    canvas.drawText(label.read(data, pos + HEADER, size), x,
                        y + (h - metrics.ascent - metrics.descent)/2, letters);
                    break;
                case 4:
                    shape.setStrokeWidth(a);
                    shape.setStrokeCap(Paint.Cap.ROUND);
                    canvas.drawLine(x, y, w, h, shape);
                    break;
                case 5:
                    canvas.drawCircle(x, y, w, shape);
                    break;
                case 7:
                    int corners = data.getInt(pos + 88);
                    if (corners < 3 || length < HEADER + 8L*corners) break;
                    path.rewind();
                    path.setFillType(Path.FillType.WINDING);
                    for (int k = 0; k < corners; k++) {
                        float px = data.getFloat(pos + HEADER + 8*k), py = data.getFloat(pos + HEADER + 4 + 8*k);
                        if (k == 0) path.moveTo(px, py); else path.lineTo(px, py);
                    }
                    path.close();
                    canvas.drawPath(path, shape);
                    break;
                case 6:
                    Bitmap image = image(data, pos, length);
                    if (image == null) break;
                    dest.set(a, b, a + data.getFloat(pos + 72), b + data.getFloat(pos + 76));
                    round(data, pos, 0);
                    canvas.save();
                    canvas.clipPath(path);
                    bitmap.setAlpha(Math.round(255 * data.getFloat(pos + 80)));
                    canvas.drawBitmap(image, null, dest, bitmap);
                    canvas.restore();
                    break;
                case 8:
                    // A hole. The picture of the film lies under the window.
                    round(data, pos, 0);
                    hole.setAlpha(Math.round(255 * data.getFloat(pos + 80)));
                    canvas.drawPath(path, hole);
                    break;
                default: break;
            }
        }
        if (textIndex < labels.size()) labels.removeAtRange(textIndex, labels.size() - textIndex);
        canvas.restoreToCount(base);
        return background;
    }
}
