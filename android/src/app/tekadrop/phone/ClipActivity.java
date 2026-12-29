package app.tekadrop.phone;

import android.app.Activity;
import android.os.Bundle;
import android.widget.Toast;

/** Invisible. Opens for a moment because Android lets only a window in front read the clipboard. */
public final class ClipActivity extends Activity {
    private boolean done;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (TekaDropService.instance == null) TekaDropService.start(this);
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused || done) return;
        done = true;
        TekaDropService service = TekaDropService.instance;
        int text = service == null || !service.sharing ? R.string.clipboard_off
                : service.shareClipboard(true) ? R.string.clipboard_sent : R.string.clipboard_empty;
        Toast.makeText(this, text, Toast.LENGTH_SHORT).show();
        finish();
    }
}
