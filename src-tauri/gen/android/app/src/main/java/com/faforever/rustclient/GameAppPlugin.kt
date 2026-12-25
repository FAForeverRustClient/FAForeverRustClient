package com.faforever.rustclient

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.core.content.FileProvider
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.security.MessageDigest

// The engine app is scfa-re or a fork that the player installs and chooses in
// Settings, at their own risk. The client never downloads or installs one, and
// starts nothing in it but replays and offline games. The client's side of it
// is in docs/notes/android-game-launch.md.
//
// - engines: the installed apps the player can choose from;
// - choose / forget: the player's choice, with the SHA-256 of the chosen app's
//   signing certificates at that moment (trust on first use): an app of that
//   package signed by anything else later is reported and never started;
// - status: the chosen app, whether it is still the one chosen, and whether
//   it takes replays from this client (the launcher contract in scfa-re's
//   android/README.md, under the app's own package name);
// - open: an offline game, which is the app's own start screen: the player
//   sets the skirmish up in the game's menus;
// - play: a replay, through the contract's `<package>.action.PLAY`, for a
//   result, with a token from the app's status provider for that one start.
//   The launcher's switches are checked here once more against the allowlist
//   that `faf_app::ports::game_app` keeps: no /gpgnet, /hostgame or /joingame
//   ever leaves the client.
private const val PREFERENCES = "engine_app"
private const val CHOSEN_PACKAGE = "package"
private const val CHOSEN_SIGNERS = "signers"

// Upstream and test builds share an id. Trust still depends on the signer
// recorded when the player chose the installed build.
private const val SCFA_RE = "dev.draiget.scfare"

// A map folder name as the contract takes it (`ports::game_app::contract_map_name`).
private val MAP_NAME = Regex("^[a-z0-9_.-]{1,64}$")

// `/replay`'s one value: a live replay this client serves on the loopback.
private val LIVE_REPLAY = Regex("^gpgnet://(?:127\\.0\\.0\\.1|localhost):(\\d{1,5})/\\d{1,10}/[A-Za-z0-9_.-]{1,64}\\.SCFAreplay$")

// The folder the Rust side hands a replay over in (`game_app::GameAppLauncher`),
// in the cache the file provider shares (`res/xml/file_paths.xml`).
private const val REPLAY_FOLDER = "game-app-replay"

@InvokeArg
class PlayArgs {
  var gameVersion: Int? = null
  var map: String? = null
  var arguments: Array<String> = emptyArray()
  var replayPath: String? = null
}

@InvokeArg
class ChooseArgs {
  var packageName: String = ""
}

@TauriPlugin
class GameAppPlugin(private val activity: Activity) : Plugin(activity) {
  private val preferences = activity.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)

  override fun load(webView: WebView) {
    super.load(webView)
    clearExpiredLogs()
  }

  override fun onResume() {
    super.onResume()
    clearExpiredLogs()
  }

  private fun clearExpiredLogs() {
    kotlin.concurrent.thread(name = "expired engine logs") { EngineLogs.clearExpired(activity) }
  }

  // The apps the player can choose from: every app with a start screen (the
  // manifest's <queries> makes them visible), scfa-re first,
  // and whether each offers the launcher contract.
  @Command
  fun engines(invoke: Invoke) {
    val manager = activity.packageManager
    @Suppress("DEPRECATION")
    val launchable = manager
      .queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
      .map { it.activityInfo.packageName }
    val names = (listOf(SCFA_RE) + launchable)
      .distinct()
      .filter { it != activity.packageName }
    val apps = JSArray()
    for (name in names) {
      val info = packageInfo(name) ?: continue
      val app = JSObject()
      app.put("packageName", name)
      app.put("label", label(name))
      app.put("versionName", info.versionName ?: "")
      app.put("contract", offersContract(name))
      app.put("known", name == SCFA_RE)
      apps.put(app)
    }
    val answer = JSObject()
    answer.put("apps", apps)
    invoke.resolve(answer)
  }

  // The player's choice. Settings has shown them, before this, that the
  // client cannot vouch for the app and that they use it at their own risk.
  @Command
  fun choose(invoke: Invoke) {
    val name = invoke.parseArgs(ChooseArgs::class.java).packageName
    if (name == activity.packageName || packageInfo(name) == null) {
      invoke.reject("no app $name is installed")
      return
    }
    val signers = signers(name)
    if (signers == null || signers.digests.isEmpty()) {
      invoke.reject("the signing certificate of $name cannot be read")
      return
    }
    preferences.edit()
      .putString(CHOSEN_PACKAGE, name)
      .putString(CHOSEN_SIGNERS, signers.digests.sorted().joinToString(","))
      .apply()
    invoke.resolve(statusOf())
  }

  @Command
  fun forget(invoke: Invoke) {
    preferences.edit().clear().apply()
    invoke.resolve(statusOf())
  }

  @Command
  fun status(invoke: Invoke) {
    invoke.resolve(statusOf())
  }

  @Command
  fun previewLogs(invoke: Invoke) = logs(invoke, false)

  @Command
  fun shareLogs(invoke: Invoke) = logs(invoke, true)

  private fun logs(invoke: Invoke, share: Boolean) {
    // Binder calls and ZIP compression can take seconds. Never block the UI.
    kotlin.concurrent.thread(name = "engine logs") {
      try {
        val name = trustedChoice() ?: throw IllegalStateException("Choose a trusted engine app first")
        if (!hasProvider(name)) throw IllegalStateException("This engine app does not provide game logs")
        val archive = EngineLogs.fetch(activity, name)
        if (archive == null) {
          invoke.resolve(JSObject()) // no file and nothing shared: no logs yet
        } else if (share) {
          val chooser = EngineLogs.chooser(activity, archive)
          activity.runOnUiThread {
            try {
              activity.startActivity(chooser)
              invoke.resolve(JSObject().put("shared", true))
            } catch (error: RuntimeException) {
              invoke.reject("Could not open the share sheet", error)
            }
          }
        } else {
          val result = JSObject()
          EngineLogs.preview(archive)?.let { (name, file) ->
            result.put("name", name)
            result.put("file", file.name)
          }
          invoke.resolve(result)
        }
      } catch (error: Exception) {
        invoke.reject(error.message ?: "Could not read the engine logs", error)
      }
    }
  }

  // An offline game: the chosen app's own start screen, as its icon opens it.
  // Answers at once; the game is the app's from then on.
  @Command
  fun open(invoke: Invoke) {
    val name = trustedChoice() ?: run {
      invoke.reject("no engine app is chosen, or it is no longer the app that was chosen")
      return
    }
    val intent = activity.packageManager.getLaunchIntentForPackage(name) ?: run {
      invoke.reject("the engine app has no start screen")
      return
    }
    try {
      activity.startActivity(intent)
      val end = JSObject()
      end.put("resultCode", Activity.RESULT_OK)
      invoke.resolve(end)
    } catch (missing: ActivityNotFoundException) {
      invoke.reject("the engine app cannot be started from here")
    }
  }

  // A replay. The answer comes when the game ends or when the engine app
  // refuses the start (`played`).
  @Command
  fun play(invoke: Invoke) {
    val args = invoke.parseArgs(PlayArgs::class.java)
    refusal(args)?.let {
      invoke.reject("the client does not start this in the engine app: $it")
      return
    }
    // The status may be older than this start: the choice is checked again.
    val name = trustedChoice() ?: run {
      invoke.reject("no engine app is chosen, or it is no longer the app that was chosen")
      return
    }
    val extra = "$name.extra."
    val intent = Intent("$name.action.PLAY").setPackage(name)
    playToken(name)?.let { intent.putExtra("${extra}TOKEN", it) }
    args.gameVersion?.let { intent.putExtra("${extra}GAME_VERSION", it) }
    args.map?.let { intent.putExtra("${extra}MAP", it) }
    if (args.arguments.isNotEmpty()) {
      intent.putExtra("${extra}LAUNCHER_ARGUMENTS", args.arguments)
    }
    // A replay goes as the intent's data, which the engine app is let read
    // for this start alone.
    args.replayPath?.let { path ->
      intent.setData(FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", File(path)))
      intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    try {
      startActivityForResult(invoke, intent, "played")
    } catch (missing: ActivityNotFoundException) {
      invoke.reject("the engine app takes no replays from another app")
    }
  }

  // How a start ended: `RESULT_FIRST_USER` with the engine app's `failure`
  // code and `message` when it refused, else nothing more.
  @ActivityCallback
  fun played(invoke: Invoke, result: ActivityResult) {
    val end = JSObject()
    end.put("resultCode", result.resultCode)
    result.data?.getStringExtra("failure")?.let { end.put("failure", it) }
    result.data?.getStringExtra("message")?.let { end.put("message", it) }
    invoke.resolve(end)
  }

  // What `status` answers.
  private fun statusOf(): JSObject {
    val status = JSObject()
    val name = preferences.getString(CHOSEN_PACKAGE, null)
    status.put("chosen", name != null)
    if (name == null) return status
    status.put("packageName", name)
    val info = packageInfo(name)
    status.put("installed", info != null)
    if (info == null) return status
    status.put("label", label(name))
    status.put("versionName", info.versionName ?: "")
    val trusted = trusted(name)
    status.put("signerKnown", trusted)
    // An app that is no longer the one chosen is asked nothing: its provider
    // could answer whatever it likes.
    if (!trusted) return status
    status.put("startScreen", activity.packageManager.getLaunchIntentForPackage(name) != null)
    // A status-only provider can report installed versions without accepting PLAY.
    val provider = hasProvider(name)
    val data = if (provider) gameData(name) else null
    val contract = when {
      !provider || !hasPlay(name) -> "none"
      data?.running == null -> "refused"
      else -> "open"
    }
    status.put("contract", contract)
    status.put("gameRunning", data?.running == true)
    data?.versions?.let { status.put("gameVersions", it) }
    return status
  }

  // Why `args` is no start the Android client makes, or null. The same rules
  // as `faf_app::ports::game_app::check_arguments`, kept here too so that no
  // code path in Rust can send a lobby switch past this file.
  private fun refusal(args: PlayArgs): String? {
    args.map?.let { if (!MAP_NAME.matches(it) || it == "." || it == "..") return "the map name $it" }
    args.gameVersion?.let { if (it < 1) return "the game version $it" }
    val words = args.arguments
    var index = 0
    var liveReplay = false
    while (index < words.size) {
      val switch = words[index]
      if (switch != "/replay" || liveReplay) return "the switch $switch"
      val value = words.getOrNull(index + 1) ?: return "$switch without its value"
      val port = LIVE_REPLAY.matchEntire(value)?.groupValues?.get(1)?.toIntOrNull()
      if (port == null || port !in 1..65535) return "$switch with the value $value"
      liveReplay = true
      index += 2
    }
    args.replayPath?.let { path ->
      if (liveReplay) return "a replay file and a live replay in one start"
      val folder = File(activity.cacheDir, REPLAY_FOLDER).canonicalFile
      if (File(path).canonicalFile.parentFile != folder) return "a replay outside the client's hand-over folder"
    }
    return null
  }

  // The chosen app, if it is installed and still the app that was chosen.
  private fun trustedChoice(): String? {
    val name = preferences.getString(CHOSEN_PACKAGE, null) ?: return null
    return if (packageInfo(name) != null && trusted(name)) name else null
  }

  // Whether `name` is signed as it was when the player chose it. One signer:
  // its certificate's history (a key the publisher rotated keeps the old one
  // in it) shares a certificate with the one recorded. Several signers, or
  // Android before 9, which knows no history: the very same certificates.
  private fun trusted(name: String): Boolean {
    val recorded = preferences.getString(CHOSEN_SIGNERS, null)
      ?.split(",")?.filter { it.isNotEmpty() }?.toSet()
      ?: return false
    if (recorded.isEmpty()) return false
    val now = signers(name) ?: return false
    return if (now.history) now.digests.any { it in recorded } else now.digests == recorded
  }

  // The SHA-256 of `name`'s signing certificates, lower-case hex; `history`
  // when they are one signer's certificate and its past ones.
  private class Signers(val digests: Set<String>, val history: Boolean)

  private fun signers(name: String): Signers? {
    val manager = activity.packageManager
    return try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        val info = manager.getPackageInfo(name, PackageManager.GET_SIGNING_CERTIFICATES).signingInfo
          ?: return null
        if (info.hasMultipleSigners()) {
          Signers(info.apkContentsSigners.map { sha256(it.toByteArray()) }.toSet(), false)
        } else {
          Signers(info.signingCertificateHistory.map { sha256(it.toByteArray()) }.toSet(), true)
        }
      } else {
        @Suppress("DEPRECATION")
        val signatures = manager.getPackageInfo(name, PackageManager.GET_SIGNATURES).signatures ?: return null
        Signers(signatures.map { sha256(it.toByteArray()) }.toSet(), false)
      }
    } catch (missing: PackageManager.NameNotFoundException) {
      null
    }
  }

  private fun packageInfo(name: String): PackageInfo? = try {
    activity.packageManager.getPackageInfo(name, 0)
  } catch (missing: PackageManager.NameNotFoundException) {
    null
  }

  private fun label(name: String): String = try {
    val manager = activity.packageManager
    manager.getApplicationLabel(manager.getApplicationInfo(name, 0)).toString()
  } catch (missing: PackageManager.NameNotFoundException) {
    name
  }

  // Whether `name` offers the launcher contract under its own package name:
  // an activity for `<package>.action.PLAY` and the status provider.
  private fun offersContract(name: String) = hasProvider(name) && hasPlay(name)

  @Suppress("DEPRECATION")
  private fun hasProvider(name: String): Boolean =
    activity.packageManager.resolveContentProvider("$name.status", 0)?.packageName == name

  @Suppress("DEPRECATION")
  private fun hasPlay(name: String): Boolean = activity.packageManager
    .queryIntentActivities(Intent("$name.action.PLAY").setPackage(name), 0).isNotEmpty()

  private class GameData(val running: Boolean?, val versions: String?)

  // The caller must be trusted before reading either column. An empty version
  // string means no data installed. A missing column or row means unknown.
  private fun gameData(name: String): GameData? = try {
    activity.contentResolver
      .query(Uri.parse("content://$name.status/game_data"), null, null, null, null)
      ?.use { cursor ->
        if (!cursor.moveToFirst()) return@use null
        val running = cursor.getColumnIndex("game_running")
        val versions = cursor.getColumnIndex("game_versions")
        GameData(
          if (running >= 0 && !cursor.isNull(running)) cursor.getLong(running) == 1L else null,
          if (versions >= 0 && !cursor.isNull(versions)) cursor.getString(versions) else null,
        )
      }
  } catch (unavailable: RuntimeException) {
    // A third-party provider can reject the query or disappear during an update.
    null
  }

  // The engine app's token for one start within 60 s, or null where it gives
  // none (a caller it does not allow). A start without one is refused with
  // CALLER, which says why.
  private fun playToken(name: String): String? = try {
    activity.contentResolver
      .call(Uri.parse("content://$name.status"), "play_token", null, null)
      ?.getString("token")
  } catch (refused: SecurityException) {
    null
  } catch (unknown: IllegalArgumentException) {
    null
  }

  private fun sha256(data: ByteArray): String =
    MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }
}
