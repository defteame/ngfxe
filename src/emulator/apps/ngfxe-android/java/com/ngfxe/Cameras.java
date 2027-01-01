// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.Manifest;
import android.annotation.SuppressLint;
import android.content.Context;
import android.graphics.ImageFormat;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.OutputConfiguration;
import android.hardware.camera2.params.SessionConfiguration;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.hardware.display.DisplayManager;
import android.media.Image;
import android.media.ImageReader;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Size;
import android.view.Display;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;

/**
 * The device's cameras for the Nokia's, by Android's camera service, and whether the person lets the app use them and
 * the microphone. A camera is open from the core's `open` to its `close` and no longer; its pictures go to the core and
 * nowhere else.
 */
final class Cameras implements Core.Devices {
  private static final String[] WHERE = {"Back camera", "Plugged-in camera", "Front camera"};

  private final Context app;
  private final CameraManager cameras;
  private final Handler on;

  /** The cameras open or opening, by the core's number; the handler's thread's. */
  private final Map<Integer, Open> open = new HashMap<>();

  Cameras(Context app) {
    this.app = app;
    cameras = app.getSystemService(CameraManager.class);
    HandlerThread t = new HandlerThread("ngfxe-camera");
    t.start();
    on = new Handler(t.getLooper());
  }

  /** Android's ids by the names we give them: the ones on the back, those plugged in, the front ones. */
  private Map<String, String> named() throws CameraAccessException {
    List<List<String>> found = new ArrayList<>();
    for (int i = 0; i < WHERE.length; i++) found.add(new ArrayList<>());
    for (String id : cameras.getCameraIdList()) {
      CameraCharacteristics of = cameras.getCameraCharacteristics(id);
      if (sizes(of).length == 0) continue; // one for depth alone
      Integer facing = of.get(CameraCharacteristics.LENS_FACING);
      boolean back = facing != null && facing == CameraCharacteristics.LENS_FACING_BACK;
      boolean front = facing != null && facing == CameraCharacteristics.LENS_FACING_FRONT;
      found.get(back ? 0 : front ? 2 : 1).add(id);
    }
    Map<String, String> ids = new LinkedHashMap<>();
    for (int i = 0; i < WHERE.length; i++) {
      for (String id : found.get(i)) {
        int n = found.get(i).indexOf(id) + 1;
        ids.put(n == 1 ? WHERE[i] : WHERE[i] + " " + n, id);
      }
    }
    return ids;
  }

  private static Size[] sizes(CameraCharacteristics of) {
    StreamConfigurationMap map = of.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
    Size[] sizes = map == null ? null : map.getOutputSizes(ImageFormat.YUV_420_888);
    return sizes == null ? new Size[0] : sizes;
  }

  @Override
  public String names() throws CameraAccessException {
    return String.join("\n", named().keySet());
  }

  @Override
  public void open(int id, String name, int across, int down) {
    on.post(
        () -> {
          Open o = new Open(id);
          open.put(id, o);
          o.start(name, across, down);
        });
  }

  @Override
  public void want(int id) {
    on.post(
        () -> {
          Open o = open.get(id);
          if (o != null) o.wanted = true;
        });
  }

  @Override
  public void close(int id) {
    on.post(
        () -> {
          Open o = open.remove(id);
          if (o != null) o.close();
        });
  }

  private static String right(String device) {
    return device.equals("camera") ? Manifest.permission.CAMERA : Manifest.permission.RECORD_AUDIO;
  }

  @Override
  public boolean allowed(String device) {
    return Rights.given(app, right(device));
  }

  @Override
  public boolean ask(String device) {
    CompletableFuture<Boolean> said = new CompletableFuture<>();
    Rights.ask(right(device), said::complete);
    try {
      return said.get();
    } catch (InterruptedException | ExecutionException e) {
      return false;
    }
  }

  /** One camera, from its opening to its end. Everything in it runs on the handler's thread. */
  private final class Open extends CameraDevice.StateCallback {
    private final int id;
    private boolean wanted;
    private boolean closed;
    private int sensor;
    private boolean front;
    private CameraDevice device;
    private ImageReader reader;

    Open(int id) {
      this.id = id;
    }

    // the core asks for the right before it opens one; taken back meanwhile, Android ends the app
    @SuppressLint("MissingPermission")
    void start(String name, int across, int down) {
      try {
        String camera = named().get(name);
        if (camera == null) {
          failed("This device has no " + name.toLowerCase(java.util.Locale.ROOT) + " now");
          return;
        }
        CameraCharacteristics of = cameras.getCameraCharacteristics(camera);
        Integer turned = of.get(CameraCharacteristics.SENSOR_ORIENTATION);
        Integer facing = of.get(CameraCharacteristics.LENS_FACING);
        sensor = turned == null ? 0 : turned;
        front = facing != null && facing == CameraCharacteristics.LENS_FACING_FRONT;
        Size[] sizes = sizes(of);
        int[][] plain = new int[sizes.length][];
        for (int i = 0; i < sizes.length; i++) plain[i] = new int[] {sizes[i].getWidth(), sizes[i].getHeight()};
        Size size = sizes[Turning.size(plain, across, down)];
        reader = ImageReader.newInstance(size.getWidth(), size.getHeight(), ImageFormat.YUV_420_888, 2);
        reader.setOnImageAvailableListener(this::picture, on);
        cameras.openCamera(camera, this, on);
      } catch (CameraAccessException e) {
        failed(why(e));
      } catch (SecurityException | IllegalArgumentException e) {
        failed("Android does not give ngfxe the camera");
      }
    }

    private String why(CameraAccessException e) {
      switch (e.getReason()) {
        case CameraAccessException.CAMERA_IN_USE:
        case CameraAccessException.MAX_CAMERAS_IN_USE:
          return "Another app has the camera";
        case CameraAccessException.CAMERA_DISABLED:
          return "The camera is switched off for all apps on this device";
        default:
          return "The camera does not answer";
      }
    }

    @Override
    public void onOpened(CameraDevice d) {
      device = d;
      if (closed) {
        d.close();
        return;
      }
      try {
        CaptureRequest.Builder b = d.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
        b.addTarget(reader.getSurface());
        CaptureRequest request = b.build();
        d.createCaptureSession(
            new SessionConfiguration(
                SessionConfiguration.SESSION_REGULAR,
                Collections.singletonList(new OutputConfiguration(reader.getSurface())),
                on::post,
                new CameraCaptureSession.StateCallback() {
                  @Override
                  public void onConfigured(CameraCaptureSession s) {
                    if (closed) return;
                    try {
                      s.setRepeatingRequest(request, null, on);
                    } catch (CameraAccessException e) {
                      failed(why(e));
                    } catch (IllegalStateException e) {
                      failed("The camera does not answer");
                    }
                  }

                  @Override
                  public void onConfigureFailed(CameraCaptureSession s) {
                    failed("The camera gives no pictures of a size that serves");
                  }
                }));
      } catch (CameraAccessException e) {
        failed(why(e));
      } catch (IllegalStateException e) {
        failed("The camera does not answer");
      }
    }

    @Override
    public void onDisconnected(CameraDevice d) {
      device = d;
      failed("Another app took the camera");
    }

    @Override
    public void onError(CameraDevice d, int error) {
      device = d;
      boolean taken = error == ERROR_CAMERA_IN_USE || error == ERROR_MAX_CAMERAS_IN_USE;
      failed(
          taken
              ? "Another app has the camera"
              : error == ERROR_CAMERA_DISABLED
                  ? "The camera is switched off for all apps on this device"
                  : "The camera stopped");
    }

    /** The camera's newest picture, each fetched so that the camera goes on, and one handed over where it is wanted. */
    private void picture(ImageReader r) {
      try (Image i = closed ? null : r.acquireLatestImage()) {
        if (i == null || !wanted) return;
        wanted = false;
        int w = i.getWidth() & ~1;
        int h = i.getHeight() & ~1;
        byte[] planes = new byte[w * h * 3 / 2];
        int at = 0;
        for (int p = 0; p < 3; p++) {
          Image.Plane of = i.getPlanes()[p];
          int half = p == 0 ? 1 : 2;
          at = Turning.plane(of.getBuffer(), of.getRowStride(), of.getPixelStride(), w / half, h / half, planes, at);
        }
        Display d = app.getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY);
        int quarters = Turning.quarters(sensor, d == null ? 0 : d.getRotation(), front);
        Core.cameraPicture(id, w, h, quarters, planes);
      }
    }

    private void failed(String why) {
      if (closed) return;
      Core.cameraFailed(id, why);
      close();
    }

    void close() {
      closed = true;
      if (device != null) device.close();
      if (reader != null) reader.close();
      reader = null;
    }
  }
}
