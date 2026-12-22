package com.faforever.rustclient

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.core.content.FileProvider
import androidx.core.os.BundleCompat
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.util.zip.ZipFile

// Read only the ZIP the chosen engine grants. Neither a provider-supplied path
// nor a ZIP entry name ever becomes a local filename.
internal object EngineLogs {
  private const val LIMIT = 64L * 1024 * 1024
  private val entries = listOf("game.log", "game.previous.log", "scfa_diag.log")

  private fun copy(input: InputStream, destination: File) {
    input.use {
      destination.outputStream().use { output ->
        val buffer = ByteArray(64 * 1024)
        var total = 0L
        while (true) {
          val count = input.read(buffer)
          if (count < 0) break
          total += count
          if (total > LIMIT) throw IOException("The engine log exceeds 64 MiB")
          output.write(buffer, 0, count)
        }
      }
    }
  }

  // Fetch immediately. The next request can revoke the engine's URI grant.
  @Suppress("DEPRECATION")
  @Synchronized
  fun fetch(context: Context, name: String): File {
    val resolver = context.contentResolver
    val authority = "$name.status"
    val result = resolver.acquireUnstableContentProviderClient(authority)?.use {
      it.call("game_logs", null, null)
    } ?: throw IOException("The engine app did not allow access to game logs")
    val uri = BundleCompat.getParcelable(result, "uri", Uri::class.java)
      ?: throw IOException(result.getString("message") ?: "The engine app returned no logs")
    val providers = context.packageManager.getPackageInfo(name, PackageManager.GET_PROVIDERS).providers
    if (uri.scheme != "content" || uri.authority == null ||
      providers?.any { it.authority == uri.authority && it.packageName == name } != true) {
      throw IOException("The game logs must come from the chosen engine app")
    }
    // Rust reads the preview from here: `ENGINE_LOGS` in src-tauri/src/game_app.rs.
    val folder = File(context.cacheDir, "engine-logs")
    folder.mkdirs()
    val expired = System.currentTimeMillis() - 24 * 60 * 60 * 1000L
    folder.listFiles()?.filter { it.lastModified() < expired }?.forEach { it.delete() }
    val archive = File.createTempFile("engine-logs-", ".zip", folder)
    try {
      copy(resolver.openInputStream(uri) ?: throw IOException("Cannot read the engine logs"), archive)
      ZipFile(archive).use { if (it.size() == 0) throw IOException("The engine log archive is empty") }
      return archive
    } catch (error: Exception) {
      archive.delete()
      throw error
    }
  }

  // Rust scans the complete log and returns the last 512 KiB, as on desktop.
  fun preview(archive: File): Pair<String, File>? {
    try {
      ZipFile(archive).use { zip ->
        val entry = entries.mapNotNull { zip.getEntry(it) }.firstOrNull { !it.isDirectory && it.size > 0 }
          ?: return null
        val file = File.createTempFile("preview-", ".log", archive.parentFile)
        try {
          copy(zip.getInputStream(entry), file)
          return entry.name to file
        } catch (error: Exception) {
          file.delete()
          throw error
        }
      }
    } finally {
      archive.delete()
    }
  }

  fun chooser(context: Context, archive: File): Intent {
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", archive)
    val send = Intent(Intent.ACTION_SEND)
      .setType("application/zip")
      .putExtra(Intent.EXTRA_STREAM, uri)
      .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newRawUri(archive.name, uri)
    return Intent.createChooser(send, null)
  }
}
