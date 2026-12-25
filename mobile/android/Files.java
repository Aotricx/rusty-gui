package org.rustygui.gallery;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Intent;
import android.content.res.Configuration;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.ImageDecoder;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.system.ErrnoException;
import android.system.OsConstants;
import android.util.SparseArray;
import android.webkit.MimeTypeMap;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.RandomAccessFile;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Files that a person chose, and files that the application makes for them. */
final class Files {
    interface Answer { void give(boolean done, byte[] data); }
    private interface Job { byte[] run() throws Exception; }
    private interface Taken { void take(Intent data); }

    private static final int REQUEST = 71;
    private static final byte[] NONE = new byte[0];
    private final Activity activity;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final ExecutorService work = Executors.newSingleThreadExecutor();
    private final SparseArray<Uri> files = new SparseArray<>();
    private final SparseArray<Place> places = new SparseArray<>();
    private int last;
    private Taken taken;

    private static final class Place {
        final String name;
        final File file;
        /** Where the person wants it, or null for the downloads. */
        final Uri to;
        RandomAccessFile out;
        Place(String name, File file, Uri to) { this.name = name; this.file = file; this.to = to; }
    }

    Files(Activity activity) {
        this.activity = activity;
        // What an earlier run left when it was stopped.
        File[] old = home().listFiles();
        if (old != null) work.execute(() -> { for (File file : old) file.delete(); });
    }
    private File home() {
        File home = new File(activity.getCacheDir(), "rusty-gui-files");
        home.mkdirs();
        return home;
    }
    private File fresh() throws IOException { return File.createTempFile("file", null, home()); }

    Uri uri(int id) { return files.get(id); }

    // Requests, with the numbers of mobile/ABI.md. An answer never comes before Rust has returned.

    void choose(boolean many, String kinds, Answer answer) {
        List<String> types = new ArrayList<>();
        for (String kind : kinds.split(",")) {
            String end = kind.startsWith(".") ? kind.substring(1) : kind;
            String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(end.toLowerCase(java.util.Locale.ROOT));
            if (type != null && !types.contains(type)) types.add(type);
            // A kind that this system does not know could not be chosen at all.
            else if (type == null && !end.isEmpty()) types.add("*/*");
        }
        boolean any = types.isEmpty() || types.contains("*/*");
        boolean photos = any && kinds.isEmpty(), films = photos;
        for (String type : types) {
            photos |= type.startsWith("image/");
            films |= type.startsWith("video/");
        }
        boolean heic = kinds.contains("heic");
        Intent browse = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, many);
        if (!any) browse.putExtra(Intent.EXTRA_MIME_TYPES, types.toArray(new String[0]));
        if (!photos && !films) { ask(browse, data -> took(data, heic, answer)); return; }
        Intent library = Build.VERSION.SDK_INT >= 33 ? new Intent(MediaStore.ACTION_PICK_IMAGES)
            : new Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE);
        library.setType(photos && films ? "*/*" : photos ? "image/*" : "video/*");
        if (Build.VERSION.SDK_INT >= 33) {
            if (photos && films) library.setType(null);
            if (many) library.putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, MediaStore.getPickImagesMaxLimit());
        } else {
            library.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, many);
            if (photos && films) library.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {"image/*", "video/*"});
        }
        boolean camera = photos && Build.VERSION.SDK_INT >= 29
            && activity.getPackageManager().hasSystemFeature("android.hardware.camera.any");
        List<String> ways = new ArrayList<>(List.of("Photo library", "Files"));
        if (camera) ways.add(1, "Take photo");
        boolean dark = (activity.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        int look = dark ? android.R.style.Theme_DeviceDefault_Dialog_Alert : android.R.style.Theme_DeviceDefault_Light_Dialog_Alert;
        new AlertDialog.Builder(activity, look).setItems(ways.toArray(new String[0]), (dialog, at) -> {
            if (at == 0) ask(library, data -> took(data, heic, answer));
            else if (camera && at == 1) photo(answer);
            else ask(browse, data -> took(data, heic, answer));
        }).setOnCancelListener(dialog -> answer.give(true, "[]".getBytes(StandardCharsets.UTF_8))).show();
    }

    private void photo(Answer answer) {
        ContentResolver all = activity.getContentResolver();
        ContentValues about = new ContentValues();
        about.put(MediaStore.MediaColumns.DISPLAY_NAME, "Photo.jpg");
        about.put(MediaStore.MediaColumns.MIME_TYPE, "image/jpeg");
        Uri shot = all.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, about);
        if (shot == null) { answer.give(false, words("The camera is not available.")); return; }
        Intent camera = new Intent(MediaStore.ACTION_IMAGE_CAPTURE).putExtra(MediaStore.EXTRA_OUTPUT, shot)
            .addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        camera.setClipData(ClipData.newRawUri(null, shot));
        ask(camera, data -> run(answer, () -> {
            JSONArray rows = new JSONArray();
            try {
                // The copy is what the app gets. The library of the person stays as it was.
                File file = fresh();
                copy(shot, file);
                if (file.length() > 0) rows.put(row(Uri.fromFile(file), "Photo.jpg", file.length(), "image/jpeg", file));
            } catch (IOException gaveUp) { /* Nothing was taken. */ }
            all.delete(shot, null, null);
            return rows.toString().getBytes(StandardCharsets.UTF_8);
        }));
    }

    private void took(Intent data, boolean heic, Answer answer) {
        List<Uri> chosen = new ArrayList<>();
        if (data != null) {
            ClipData several = data.getClipData();
            for (int i = 0; several != null && i < several.getItemCount(); i++) chosen.add(several.getItemAt(i).getUri());
            if (several == null && data.getData() != null) chosen.add(data.getData());
        }
        run(answer, () -> {
            JSONArray rows = new JSONArray();
            for (Uri uri : chosen) rows.put(picked(uri, heic));
            return rows.toString().getBytes(StandardCharsets.UTF_8);
        });
    }
    /** Stays where it is when its bytes can be read from any place. Otherwise it becomes a copy. */
    private JSONObject picked(Uri uri, boolean heic) throws IOException, JSONException {
        ContentResolver all = activity.getContentResolver();
        String name = "file", type = all.getType(uri);
        long size = -1;
        try (Cursor about = all.query(uri, new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE}, null, null, null)) {
            if (about != null && about.moveToFirst()) {
                if (!about.isNull(0)) name = about.getString(0);
            }
        } catch (RuntimeException unsaid) { /* It has no name then. */ }
        if (!heic && type != null && type.startsWith("image/hei")) {
            // Few programs read what some phones store. JPEG is for everybody.
            File file = fresh();
            Bitmap picture = ImageDecoder.decodeBitmap(ImageDecoder.createSource(all, uri),
                (decoder, info, source) -> decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE));
            try (OutputStream out = new FileOutputStream(file)) { picture.compress(Bitmap.CompressFormat.JPEG, 90, out); }
            return row(Uri.fromFile(file), name.replaceFirst("\\.[^.]*$", "") + ".jpg", file.length(), "image/jpeg", file);
        }
        try (ParcelFileDescriptor file = all.openFileDescriptor(uri, "r")) {
            if (file != null) {
                android.system.Os.lseek(file.getFileDescriptor(), 0, OsConstants.SEEK_SET);
                size = file.getStatSize();
            }
        } catch (ErrnoException | IOException pipe) { size = -1; }
        if (size >= 0) return row(uri, name, size, type, null);
        File file = fresh();
        copy(uri, file);
        return row(Uri.fromFile(file), name, file.length(), type, file);
    }
    private JSONObject row(Uri uri, String name, long size, String type, File file) throws JSONException {
        int id;
        synchronized (files) {
            id = ++last;
            files.put(id, uri);
        }
        JSONObject row = new JSONObject().put("file", id).put("name", name).put("size", size).put("type", type == null ? "" : type);
        return file == null ? row : row.put("path", file.getPath());
    }
    private void copy(Uri from, File to) throws IOException {
        try (InputStream in = activity.getContentResolver().openInputStream(from); OutputStream out = new FileOutputStream(to)) {
            if (in == null) throw new IOException("The file cannot be read.");
            byte[] part = new byte[1 << 16];
            for (int n; (n = in.read(part)) > 0;) out.write(part, 0, n);
        }
    }

    void read(int id, long at, int count, Answer answer) {
        Uri uri = files.get(id);
        if (uri == null) { answer.give(false, words("The file is gone. Choose it again.")); return; }
        run(answer, () -> {
            try (ParcelFileDescriptor file = activity.getContentResolver().openFileDescriptor(uri, "r");
                 FileInputStream in = new FileInputStream(file.getFileDescriptor())) {
                ByteBuffer data = ByteBuffer.allocate(count);
                while (data.hasRemaining() && in.getChannel().read(data, at + data.position()) > 0) { /* The next part. */ }
                return java.util.Arrays.copyOf(data.array(), data.position());
            }
        });
    }
    void forget(int id) {
        Uri uri;
        synchronized (files) {
            uri = files.get(id);
            files.remove(id);
        }
        if (uri != null && "file".equals(uri.getScheme())) work.execute(() -> new File(uri.getPath()).delete());
    }

    void save(String name, boolean ask, Answer answer) {
        String safe = name.replaceAll("[/\\\\:]", "-");
        String called = safe.isEmpty() ? "download" : safe;
        // Before Android 10 only the person can put a file where others find it.
        if (!ask && Build.VERSION.SDK_INT >= 29) { place(called, null, answer); return; }
        ask(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
            .setType(type(called)).putExtra(Intent.EXTRA_TITLE, called), data -> {
                if (data == null || data.getData() == null) answer.give(true, NONE);
                else place(called, data.getData(), answer);
            });
    }
    private void place(String name, Uri to, Answer answer) {
        try {
            Place place = new Place(name, fresh(), to);
            place.out = new RandomAccessFile(place.file, "rw");
            places.put(++last, place);
            answer.give(true, words(String.valueOf(last)));
        } catch (IOException e) { answer.give(false, words(why(e))); }
    }
    void write(int id, long at, byte[] data, Answer answer) {
        Place place = places.get(id);
        if (place == null) { answer.give(false, words("Stopped")); return; }
        run(answer, () -> {
            place.out.seek(at);
            place.out.write(data);
            return NONE;
        });
    }
    void finish(int id, boolean keep, String type, Answer answer) {
        Place place = places.get(id);
        places.remove(id);
        if (place == null) { answer.give(false, words("Stopped")); return; }
        run(answer, () -> {
            place.out.close();
            if (keep) return new JSONArray().put(row(Uri.fromFile(place.file), place.name, place.file.length(), type, place.file))
                .toString().getBytes(StandardCharsets.UTF_8);
            ContentResolver all = activity.getContentResolver();
            Uri to = place.to;
            ContentValues about = new ContentValues();
            if (to == null) {
                about.put(MediaStore.MediaColumns.DISPLAY_NAME, place.name);
                about.put(MediaStore.MediaColumns.MIME_TYPE, type(place.name));
                about.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS);
                about.put(MediaStore.MediaColumns.IS_PENDING, 1);
                to = all.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, about);
            }
            try (InputStream in = new FileInputStream(place.file); OutputStream out = to == null ? null : all.openOutputStream(to, "wt")) {
                if (out == null) throw new IOException("The file could not be saved there.");
                byte[] part = new byte[1 << 16];
                for (int n; (n = in.read(part)) > 0;) out.write(part, 0, n);
            } finally { place.file.delete(); }
            if (place.to == null) {
                about.clear();
                about.put(MediaStore.MediaColumns.IS_PENDING, 0);
                all.update(to, about, null, null);
            }
            return NONE;
        });
    }
    void discard(int id) {
        Place place = places.get(id);
        places.remove(id);
        if (place != null) work.execute(() -> {
            try { place.out.close(); } catch (IOException e) { /* It goes anyway. */ }
            place.file.delete();
        });
    }
    void clear() {
        while (places.size() > 0) discard(places.keyAt(0));
        while (files.size() > 0) forget(files.keyAt(0));
        work.shutdown();
    }

    private static String type(String name) {
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(
            name.substring(name.lastIndexOf('.') + 1).toLowerCase(java.util.Locale.ROOT));
        return type == null ? "application/octet-stream" : type;
    }
    private static byte[] words(String text) { return text.getBytes(StandardCharsets.UTF_8); }
    private static String why(Exception e) {
        for (Throwable t = e; t != null; t = t.getCause())
            if (t instanceof ErrnoException && ((ErrnoException)t).errno == OsConstants.ENOSPC) return "There is no room left on this device.";
        return e.getMessage() == null ? "That did not work." : e.getMessage();
    }
    private void run(Answer answer, Job job) {
        work.execute(() -> {
            byte[] data;
            boolean done = true;
            try { data = job.run(); }
            catch (Exception e) {
                done = false;
                data = words(why(e));
            }
            byte[] given = data;
            boolean well = done;
            ui.post(() -> answer.give(well, given));
        });
    }

    private void ask(Intent intent, Taken take) {
        // An earlier question that never came back counts as given up.
        if (taken != null) taken.take(null);
        taken = take;
        try { activity.startActivityForResult(intent, REQUEST); }
        catch (android.content.ActivityNotFoundException e) { result(REQUEST, Activity.RESULT_CANCELED, null); }
    }
    void result(int request, int code, Intent data) {
        if (request != REQUEST || taken == null) return;
        Taken take = taken;
        taken = null;
        take.take(code == Activity.RESULT_OK && data != null ? data : null);
    }
}
