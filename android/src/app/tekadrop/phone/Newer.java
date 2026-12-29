package app.tekadrop.phone;

import android.app.Notification;
import android.app.NotificationManager;
import android.content.ClipDescription;
import android.content.Context;
import android.content.Intent;
import android.os.PersistableBundle;

/** Calls that are newer than the Android files this is compiled with. All exist since Android 8. */
final class Newer {
    private Newer() {}

    static final int IMMUTABLE = 1 << 26;
    static final int LOW = 2;
    static final int HIGH = 4;

    static void channel(NotificationManager manager, String id, String name, int importance) {
        try {
            Class<?> type = Class.forName("android.app.NotificationChannel");
            Object channel = type.getConstructor(String.class, CharSequence.class, int.class).newInstance(id, name, importance);
            NotificationManager.class.getMethod("createNotificationChannel", type).invoke(manager, channel);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    static Notification.Builder notification(Context context, String channel) {
        try {
            return Notification.Builder.class.getConstructor(Context.class, String.class).newInstance(context, channel);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    static void startForegroundService(Context context, Intent intent) {
        try {
            Context.class.getMethod("startForegroundService", Intent.class).invoke(context, intent);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    /** When the clipboard was filled, in milliseconds since 1970. */
    static long time(ClipDescription clip) {
        try {
            return (Long) ClipDescription.class.getMethod("getTimestamp").invoke(clip);
        } catch (ReflectiveOperationException e) {
            return 0;
        }
    }

    /** Password managers mark their text since Android 13; many did before. */
    static boolean secret(ClipDescription clip) {
        try {
            PersistableBundle extras = (PersistableBundle) ClipDescription.class.getMethod("getExtras").invoke(clip);
            return extras != null && extras.getBoolean("android.content.extra.IS_SENSITIVE", false);
        } catch (ReflectiveOperationException e) {
            return false;
        }
    }
}
