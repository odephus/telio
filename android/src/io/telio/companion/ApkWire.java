package io.telio.companion;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;

final class ApkWire {
    static final int MAX_BYTES = 8 * 1024 * 1024;
    private static final char[] HEX = "0123456789abcdef".toCharArray();

    final String version;
    final int length;
    final String hash;

    private ApkWire(String version, int length, String hash) {
        this.version = version;
        this.length = length;
        this.hash = hash;
    }

    static boolean validVersion(String value) {
        return value != null && value.matches("[0-9]{1,6}(?:\\.[0-9]{1,6}){2}(?:-(?:preview|rc)\\.[0-9]{1,6})?");
    }

    static boolean validHash(String value) {
        return value != null && value.matches("[0-9a-f]{64}");
    }

    static ApkWire parse(String line) throws IOException {
        String[] fields = line.split("\\|", -1);
        if (fields.length == 4 && "TELIO/APK".equals(fields[0]) && validVersion(fields[1])
                && fields[2].matches("[0-9]{1,7}") && validHash(fields[3])) {
            int length = Integer.parseInt(fields[2]);
            if (length > 0 && length <= MAX_BYTES) return new ApkWire(fields[1], length, fields[3]);
        }
        // A malformed header has no trustworthy frame length. Close this link before reading more commands.
        throw new IOException("Invalid Telio APK frame");
    }

    boolean copy(InputStream input, OutputStream output) throws IOException {
        MessageDigest digest = sha256();
        byte[] buffer = new byte[4096];
        int remaining = length;
        while (remaining > 0) {
            int count = input.read(buffer, 0, Math.min(buffer.length, remaining));
            if (count <= 0) throw new IOException("Incomplete Telio APK");
            if (output != null) output.write(buffer, 0, count);
            digest.update(buffer, 0, count);
            remaining -= count;
        }
        return encode(digest.digest()).equals(hash);
    }

    static String digest(InputStream input) throws IOException {
        MessageDigest digest = sha256();
        byte[] buffer = new byte[4096];
        int count;
        while ((count = input.read(buffer)) > 0) digest.update(buffer, 0, count);
        return encode(digest.digest());
    }

    private static MessageDigest sha256() {
        try { return MessageDigest.getInstance("SHA-256"); }
        catch (NoSuchAlgorithmException unavailable) { throw new AssertionError(unavailable); }
    }

    private static String encode(byte[] bytes) {
        char[] result = new char[bytes.length * 2];
        for (int i = 0; i < bytes.length; i++) {
            result[2 * i] = HEX[(bytes[i] >>> 4) & 15];
            result[2 * i + 1] = HEX[bytes[i] & 15];
        }
        return new String(result);
    }
}
