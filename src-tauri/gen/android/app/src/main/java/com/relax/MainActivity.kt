package com.relax

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.webkit.JavascriptInterface
import android.webkit.WebView
import android.view.View
import android.view.ViewGroup
import androidx.activity.enableEdgeToEdge
import androidx.core.content.FileProvider
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    // Expose a native Android update bridge to the Relax SPA:
    // RelaxAndroid.update(apkUrl) downloads the release APK and opens Android's
    // package-installer confirmation. Silent restart+replace needs device-owner /
    // system installer privileges; Android always requires user confirmation.
    window?.decorView?.rootView?.post {
      val webview = findWebView(window?.decorView?.rootView)
      webview?.addJavascriptInterface(RelaxAndroidBridge(), "RelaxAndroid")
      // If Tauri already loaded the page before injection, reload once so JS can see it.
      if (webview?.url != null) webview.reload()
    }
  }

  private fun findWebView(root: View?): WebView? {
    if (root == null) return null
    if (root is WebView) return root
    if (root is ViewGroup) {
      for (i in 0 until root.childCount) {
        val found = findWebView(root.getChildAt(i))
        if (found != null) return found
      }
    }
    return null
  }

  inner class RelaxAndroidBridge {
    @JavascriptInterface
    fun canInstall(): Boolean {
      return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        packageManager.canRequestPackageInstalls()
      } else true
    }

    @JavascriptInterface
    fun openInstallPermission() {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !packageManager.canRequestPackageInstalls()) {
        val intent = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES)
          .setData(Uri.parse("package:$packageName"))
          .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        runOnUiThread { startActivity(intent) }
      }
    }

    @JavascriptInterface
    fun update(url: String): Boolean {
      val targetUrl = url.trim()
      if (!targetUrl.startsWith("https://github.com/") && !targetUrl.startsWith("https://objects.githubusercontent.com/") && !targetUrl.startsWith("https://release-assets.githubusercontent.com/") && !targetUrl.startsWith("https://api.github.com/")) {
        // Release assets are GitHub-hosted; refuse unknown hosts.
        return false
      }
      Thread {
        try {
          if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !packageManager.canRequestPackageInstalls()) {
            openInstallPermission()
            return@Thread
          }

          val apk = File(cacheDir, "relax-update.apk")
          val tmp = File(cacheDir, "relax-update.apk.download")
          if (tmp.exists()) tmp.delete()
          if (apk.exists()) apk.delete()

          val conn = (URL(targetUrl).openConnection() as HttpURLConnection).apply {
            instanceFollowRedirects = true
            connectTimeout = 30000
            readTimeout = 300000
            setRequestProperty("User-Agent", "Relax-Android-Update/0.1.4")
            setRequestProperty("Accept", "application/vnd.android.package-archive,application/octet-stream,*/*")
          }
          val maxBytes = 250L * 1024L * 1024L
          val inStream = conn.inputStream
          val outStream = FileOutputStream(tmp)
          val buf = ByteArray(64 * 1024)
          var total = 0L
          while (true) {
            val n = inStream.read(buf)
            if (n <= 0) break
            total += n.toLong()
            if (total > maxBytes) throw IllegalStateException("update too large")
            outStream.write(buf, 0, n)
          }
          outStream.flush()
          outStream.close()
          inStream.close()
          conn.disconnect()
          if (total < 1024L) throw IllegalStateException("downloaded update too small")
          // Basic ZIP/APK sanity check (APKs start with PK).
          val magic = ByteArray(2)
          FileInputStream(tmp).use { it.read(magic) }
          if (magic[0] != 0x50.toByte() || magic[1] != 0x4B.toByte()) throw IllegalStateException("not an APK")
          if (!tmp.renameTo(apk)) {
            tmp.copyTo(apk, overwrite = true)
            tmp.delete()
          }
          launchInstaller(apk)
        } catch (t: Throwable) {
          t.printStackTrace()
        }
      }.start()
      return true
    }

    @JavascriptInterface
    fun updateFile(): Boolean {
      return true
    }
  }

  private fun launchInstaller(apk: File) {
    runOnUiThread {
      try {
        val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", apk)
        val intent = Intent(Intent.ACTION_VIEW)
          .setDataAndType(uri, "application/vnd.android.package-archive")
          .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
          .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        startActivity(intent)
      } catch (t: Throwable) {
        t.printStackTrace()
      }
    }
  }
}
