//! Real executable workflows. All generated inputs stay under a fresh temporary directory.
use super::*;
use tempfile::{TempDir, tempdir};

fn project(files: &[(&str, &str)]) -> TempDir {
    let dir = tempdir().unwrap();
    for (path, contents) in files {
        let p = dir.path().join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, contents).unwrap();
    }
    dir
}

fn run(root: &Path, kind: Kind, picker: &Picker, label: &str) -> String {
    let cancel = Cancel::default();
    let catalog = Catalog::scan(root, &cancel).unwrap();
    let module = catalog.modules.iter().find(|m| m.kind == kind).unwrap();
    let mut steps = picker
        .actions(module, &catalog)
        .0
        .into_iter()
        .find(|p| p.name == label)
        .unwrap_or_else(|| panic!("Missing {kind:?} command {label}"))
        .steps;
    let mut result = String::new();
    for step in &mut steps {
        step.timeout = Some(Duration::from_secs(420));
        let bytes = step
            .capture(&cancel)
            .unwrap_or_else(|e| panic!("{kind:?} {label}: {e}"));
        result.push_str(&String::from_utf8_lossy(&bytes));
    }
    result
}

#[test]
#[ignore = "requires Node, npm, Bash and Python"]
fn script_development() {
    let dir = project(&[
        (
            "package.json",
            r#"{"name":"integration","private":true,"scripts":{"test":"node run.js"}}"#,
        ),
        (
            "run.js",
            "console.log([10, 12, 20].reduce((n, x) => n + x))\n",
        ),
        ("pyproject.toml", "[project]\nname='demo'\nversion='1.0'\n"),
        ("run.py", "print(sum([10,12,20]))\n"),
        ("run.sh", "echo $((10 + 12 + 20))\n"),
    ]);
    let root = dir.path();
    let mut picker = Picker::default();
    picker.reset();
    assert!(run(root, Web, &picker, "Run test").trim().ends_with("42"));
    for (kind, entry, label) in [
        (Web, "run.js", "Node"),
        (Python, "run.py", "Run"),
        (Shell, "run.sh", "Run"),
    ] {
        picker.entry = entry.into();
        assert_eq!(run(root, kind, &picker, label).trim(), "42");
    }
}

#[test]
#[ignore = "requires a C++ compiler, Make, CMake with CTest and Ninja"]
fn native_build_tools() {
    let dir = project(&[
        (
            "CMakeLists.txt",
            "cmake_minimum_required(VERSION 3.16)\nproject(ToolCheck LANGUAGES CXX)\nenable_testing()\nadd_executable(num main.cpp)\nadd_test(NAME verify COMMAND num)\n",
        ),
        (
            "main.cpp",
            "#include <iostream>\nint main(){ const auto n=6*7;std::cout<<n;return n!=42;}\n",
        ),
        (
            "Makefile",
            "test:\n\t$(CXX) main.cpp -o mcheck\n\t./mcheck\n",
        ),
        (
            "build.ninja",
            "rule cc\n  command = c++ main.cpp -o ncheck\nbuild ncheck: cc main.cpp\n",
        ),
    ]);
    let root = dir.path();
    let picker = Picker::default();
    for label in ["Configure", "Build"] {
        run(root, CMake, &picker, label);
    }
    assert!(run(root, CMake, &picker, "Test").contains("100% tests passed"));
    assert!(run(root, Make, &picker, "Test").trim().ends_with("42"));
    run(root, Ninja, &picker, "Build");
    let check = Step::new(root, root.join("ncheck"), &[]);
    assert_eq!(check.capture(&Cancel::default()).unwrap(), b"42");
}

#[test]
#[ignore = "requires a Go development toolchain"]
fn go_module() {
    let dir = project(&[
        ("go.mod", "module local.example/command\n\ngo 1.21\n"),
        (
            "main.go",
            "package main\nimport \"fmt\"\nfunc main() { fmt.Println(6*7) }\n",
        ),
    ]);
    let picker = Picker::default();
    run(dir.path(), Go, &picker, "Build");
    assert_eq!(run(dir.path(), Go, &picker, "Run").trim(), "42");
}

#[test]
#[ignore = "requires JDK 17, Gradle 8.11.1, a prepared SDK 35 with build-tools 35.0.0 and Google Maven"]
fn android_debug() {
    let sdk = PathBuf::from(std::env::var_os("ANDROID_HOME").expect("Set ANDROID_HOME"));
    assert!(sdk.join("platforms/android-35/android.jar").is_file());
    assert!(sdk.join("build-tools/35.0.0").is_dir());
    let dir = project(&[
        (
            "settings.gradle",
            "pluginManagement { repositories { google(); mavenCentral(); gradlePluginPortal() } }\ndependencyResolutionManagement { repositories { google(); mavenCentral() } }\nrootProject.name='EditorProbe'\ninclude ':app'\n",
        ),
        (
            "gradle.properties",
            "android.builder.sdkDownload=false\nandroid.useAndroidX=true\norg.gradle.daemon=false\norg.gradle.workers.max=2\n",
        ),
        (
            "app/build.gradle",
            r#"plugins { id 'com.android.application' version '8.9.2' }
android {
    namespace 'org.example.sigilcheck'
    compileSdk 35
    defaultConfig {
        applicationId 'org.example.sigilcheck'
        minSdk 24
        targetSdk 35
        versionCode 1
        versionName '1.0'
        testInstrumentationRunner 'androidx.test.runner.AndroidJUnitRunner'
    }
}
dependencies {
    testImplementation 'junit:junit:4.13.2'
    androidTestImplementation 'androidx.test:runner:1.6.2'
    androidTestImplementation 'androidx.test.ext:junit:1.2.1'
    androidTestImplementation 'androidx.test:core:1.6.1'
}
"#,
        ),
        (
            "app/src/main/AndroidManifest.xml",
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application android:label="EditorProbe"><activity android:name=".Main" android:exported="true"><intent-filter><action android:name="android.intent.action.MAIN"/><category android:name="android.intent.category.LAUNCHER"/></intent-filter></activity></application></manifest>"#,
        ),
        (
            "app/src/main/java/org/example/sigilcheck/Main.java",
            r#"package org.example.sigilcheck;
public class Main extends android.app.Activity {
    public void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        android.widget.TextView v = new android.widget.TextView(this);
        v.setText(Calculator.value());
        setContentView(v);
        android.util.Log.i("SigilProbe", "Created " + v.getText());
    }
}
"#,
        ),
        (
            "app/src/main/java/org/example/sigilcheck/Calculator.java",
            "package org.example.sigilcheck; public class Calculator { static String value() { return String.valueOf(6*7); } }",
        ),
        (
            "app/src/test/java/org/example/sigilcheck/CalculatorTest.java",
            "package org.example.sigilcheck; public class CalculatorTest { @org.junit.Test public void result() { org.junit.Assert.assertEquals(\"42\", Calculator.value()); } }",
        ),
        (
            "app/src/androidTest/java/org/example/sigilcheck/ViewTest.java",
            r#"package org.example.sigilcheck;
import androidx.test.core.app.ActivityScenario;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import android.view.ViewGroup;
import android.widget.TextView;
@org.junit.runner.RunWith(AndroidJUnit4.class)
public class ViewTest {
    @org.junit.Test public void launches() {
        try (ActivityScenario<Main> scenario = ActivityScenario.launch(Main.class)) {
            scenario.onActivity(a -> {
                ViewGroup container = a.findViewById(android.R.id.content);
                TextView text = (TextView)container.getChildAt(0);
                org.junit.Assert.assertEquals("42", text.getText().toString());
            });
        }
    }
}
"#,
        ),
    ]);
    let mut picker = Picker::default();
    picker.reset();
    let root = dir.path();
    for (label, output) in [
        ("APK", "app/build/outputs/apk/debug/app-debug.apk"),
        ("AAB", "app/build/outputs/bundle/debug/app-debug.aab"),
    ] {
        run(root, Android, &picker, label);
        let file = root.join(output);
        assert!(file.metadata().unwrap().len() > 1000);
        assert!(fs::read(&file).unwrap().starts_with(b"PK"));
        println!("{label} generated {} bytes", file.metadata().unwrap().len());
    }
    run(root, Android, &picker, "Unit tests");
    let report = root.join(
        "app/build/test-results/testDebugUnitTest/TEST-org.example.sigilcheck.CalculatorTest.xml",
    );
    assert!(
        fs::read_to_string(report)
            .unwrap()
            .contains(r#"name="result""#)
    );
    println!("Verified the Android module's JVM unit test report.");
    if let Ok(name) = env::var("SIGIL_TEST_AVD") {
        android_emulator(root, picker, &name);
    }
}

fn android_emulator(root: &Path, mut picker: Picker, name: &str) {
    assert_eq!(env::var("SIGIL_RUNNER").as_deref(), Ok("github-hosted"));
    assert!(name.starts_with("Sigil_"));
    picker.device = "emulator-5580".into();
    picker.apk = "app/build/outputs/apk/debug/app-debug.apk".into();
    picker.activity = "org.example.sigilcheck/.Main".into();
    let adb = |args: &[&str]| {
        let mut command = vec!["-s", picker.device.as_str()];
        command.extend_from_slice(args);
        let mut step = Step::new(root, "adb", &command);
        step.timeout = Some(Duration::from_secs(30));
        String::from_utf8(step.capture(&Cancel::default()).unwrap()).unwrap()
    };
    let action = |label| run(root, Android, &picker, label);
    assert_eq!(adb(&["emu", "avd", "name"]).lines().next(), Some(name));
    assert!(action("AVDs").lines().any(|line| line == name));
    let devices = action("Devices");
    let connected: Vec<_> = devices.lines().skip(1).filter(|s| !s.is_empty()).collect();
    assert_eq!(connected.len(), 1, "{devices}");
    assert!(connected[0].starts_with(&picker.device));
    assert!(action("Install APK").contains("Success"));
    let launched = action("Launch");
    assert!(launched.contains("Starting: Intent"), "{launched}");
    let mut displayed = false;
    for _ in 0..8 {
        let layout = "/data/local/tmp/sigil-window.xml";
        adb(&["shell", "uiautomator", "dump", layout]);
        let xml = adb(&["exec-out", "cat", layout]);
        if xml.contains(r#"package="org.example.sigilcheck""#) && xml.contains(r#"text="42""#) {
            displayed = true;
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    assert!(displayed, "Expected application text did not appear");
    let logs = adb(&["logcat", "-d", "-s", "SigilProbe:I"]);
    assert!(logs.contains("Created 42"));
    println!("Verified installation, activity launch, UI text and Logcat on {name}.");
    let instrumentation = action("Instrumentation");
    assert!(
        instrumentation.contains("BUILD SUCCESSFUL"),
        "{instrumentation}"
    );
    let reports = root.join("app/build/outputs/androidTest-results/connected");
    assert!(
        ignore::WalkBuilder::new(reports)
            .standard_filters(false)
            .build()
            .flatten()
            .any(|entry| {
                entry.path().extension().is_some_and(|ext| ext == "xml")
                    && fs::read_to_string(entry.path())
                        .is_ok_and(|s| s.contains("ViewTest") && s.contains("launches"))
            })
    );
    println!("Verified Android instrumentation test report.");
    action("Stop emulator");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires Xcode with an iOS Simulator runtime"]
fn apple_platforms() {
    let dir = project(&[
        (
            "Package.swift",
            "// swift-tools-version: 5.9\nimport PackageDescription\nlet package = Package(name: \"Probe\", platforms: [.iOS(.v16)], products: [.library(name:\"Probe\",targets:[\"Probe\"])], targets:[.target(name:\"Probe\"), .testTarget(name:\"ProbeTests\",dependencies:[\"Probe\"])])\n",
        ),
        (
            "Sources/Probe/Probe.swift",
            "public func product(_ a: Int, _ b: Int) -> Int { a * b }\n",
        ),
        (
            "Tests/ProbeTests/ProbeTests.swift",
            "import XCTest\nimport Probe\nfinal class ProductTests: XCTestCase { func testProduct() { XCTAssertEqual(product(6,7),42) } }\n",
        ),
    ]);
    let mut picker = Picker::default();
    picker.reset();
    let root = dir.path();
    run(root, Swift, &picker, "Build package");
    run(root, Swift, &picker, "Test package");
    run(root, Swift, &picker, "Xcode version");
    let devices = run(root, Swift, &picker, "Simulators");
    let id = regex::Regex::new(r"iPhone[^\n]*?\(([A-Fa-f0-9-]{36})\)")
        .unwrap()
        .captures(&devices)
        .expect("Install an available iOS Simulator")[1]
        .to_owned();
    picker.device = id;
    picker.scheme = "Probe".into();
    let out = run(root, Swift, &picker, "Build");
    assert!(out.contains("BUILD SUCCEEDED"));
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "run validation/apple/run.sh on a Mac with an iOS simulator runtime"]
fn ios_application() {
    let root = PathBuf::from(env::var_os("SIGIL_TEST_APP").expect("Use validation/apple/run.sh"));
    let mut picker = Picker::default();
    picker.reset();
    picker.device = env::var("SIGIL_TEST_SIMULATOR").expect("Need a disposable iPhone simulator");
    assert!(
        regex::Regex::new(r"^[A-Fa-f0-9-]{36}$")
            .unwrap()
            .is_match(&picker.device)
    );
    picker.scheme = "SigilProbe".into();
    picker.app = root
        .join("Products/SigilProbe.app")
        .to_string_lossy()
        .into_owned();
    picker.bundle = "org.example.SigilProbe".into();
    let action = |name: &str| run(&root, Apple, &picker, name);
    assert!(action("Schemes / targets").contains(&picker.scheme));
    assert!(action("Build").contains("BUILD SUCCEEDED"));
    assert!(Path::new(&picker.app).is_dir());
    action("Start simulator");
    let simctl = |args: &[&str]| {
        let mut step = Step::new(&root, "xcrun", args);
        step.timeout = Some(Duration::from_secs(240));
        let bytes = step.capture(&Cancel::default()).unwrap();
        String::from_utf8(bytes).unwrap().trim().to_owned()
    };
    simctl(&["simctl", "bootstatus", &picker.device]);
    action("Install app");
    let launch = action("Launch");
    assert!(launch.contains(&picker.bundle), "{launch}");
    let container = simctl(&[
        "simctl",
        "get_app_container",
        &picker.device,
        &picker.bundle,
        "data",
    ]);
    let marker = Path::new(&container).join("Documents/ready.txt");
    for _ in 0..240 {
        if marker.is_file() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    assert_eq!(fs::read_to_string(marker).unwrap(), "view appeared");
    action("Stop simulator");
    println!("Verified app launch and SwiftUI onAppear inside iOS Simulator.");
}

#[test]
#[ignore = "requires Node.js, pnpm, Yarn and Bun on PATH"]
fn package_manager_scripts() {
    for (file, expected) in [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
    ] {
        let dir = project(&[
            (
                "app/package.json",
                r#"{"name":"local-app","version":"1.0.0","private":true,"scripts":{"test":"node integration.cjs"}}"#,
            ),
            (
                "app/integration.cjs",
                r#"const fs = require('node:fs');
const agent = process.env.npm_config_user_agent || '';
const executable = process.env.npm_execpath || '';
fs.writeFileSync('proof.json', JSON.stringify({agent,executable,answer:[12,30].reduce((a,b)=>a+b)}));
"#,
            ),
        ]);
        let root = dir.path();
        let module = root.join("app");
        // The fixture has no dependencies. Check locked tool selection
        // without installing packages or allowing a version manager to run.
        let lock = match expected {
            "pnpm" => "lockfileVersion: '9.0'\nimporters:\n  .: {}\n",
            "yarn" => "# yarn lockfile v1\n",
            _ => {
                r#"{"lockfileVersion": 1, "workspaces": {"": {"name":"local-app"}}, "packages": {}}"#
            }
        };
        fs::write(module.join(file), lock).unwrap();
        let catalog = Catalog::scan(root, &Cancel::default()).unwrap();
        let web = catalog.modules.iter().find(|m| m.kind == Web).unwrap();
        assert_eq!(web.manager, expected);
        let mut picker = Picker::default();
        picker.reset();
        assert!(!module.join("proof.json").exists());
        run(root, Web, &picker, "Run test");
        let result: serde_json::Value =
            serde_json::from_slice(&fs::read(module.join("proof.json")).unwrap()).unwrap();
        assert_eq!(result["answer"], 42);
        let agent = result["agent"].as_str().unwrap();
        let executable = result["executable"].as_str().unwrap();
        assert!(
            agent.starts_with(&format!("{expected}/")) || executable.contains(expected),
            "wrong runner for {expected}: {result}"
        );
        assert!(!root.join("proof.json").exists());
    }
}

#[test]
#[ignore = "requires Maven, a JDK and access to Maven Central or a populated local cache"]
fn maven_java_project() {
    let dir = project(&[
        (
            "pom.xml",
            r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
<modelVersion>4.0.0</modelVersion>
<groupId>local.sigil</groupId><artifactId>calculator</artifactId><version>1.0</version>
<properties><maven.compiler.source>17</maven.compiler.source><maven.compiler.target>17</maven.compiler.target><project.build.sourceEncoding>UTF-8</project.build.sourceEncoding></properties>
<dependencies><dependency><groupId>junit</groupId><artifactId>junit</artifactId><version>4.13.2</version><scope>test</scope></dependency></dependencies>
</project>"#,
        ),
        (
            "src/main/java/Calculator.java",
            "public class Calculator { public int area(int x, int y) { return x * y; } }",
        ),
        (
            "src/test/java/AreaTest.java",
            "public class AreaTest { @org.junit.Test public void rectangular() { org.junit.Assert.assertEquals(42, new Calculator().area(6, 7)); } }",
        ),
    ]);
    let root = dir.path();
    let picker = Picker::default();
    run(root, Maven, &picker, "Build");
    assert!(
        root.join("target/calculator-1.0.jar")
            .metadata()
            .unwrap()
            .len()
            > 0
    );
    let report = root.join("target/surefire-reports/AreaTest.txt");
    fs::remove_file(&report).unwrap();
    run(root, Maven, &picker, "Test");
    assert!(
        fs::read_to_string(report)
            .unwrap()
            .contains("Tests run: 1, Failures: 0, Errors: 0")
    );
    run(root, Maven, &picker, "Clean");
    assert!(!root.join("target").exists());
}

#[test]
#[ignore = "requires Bazel 7 and its platform tools"]
fn bazel_workspace() {
    let dir = project(&[
        ("WORKSPACE", "workspace(name = \"workflow\")\n"),
        (
            ".bazelrc",
            "startup --batch\ncommon --noenable_bzlmod\nbuild --spawn_strategy=local\n",
        ),
        (
            "BUILD",
            r#"genrule(
    name = "build_message",
    srcs = ["message.txt"],
    outs = ["greeting.txt"],
    cmd = "cat $(location message.txt) > $@",
)
"#,
        ),
        ("message.txt", "built with Bazel\n"),
    ]);
    let root = dir.path();
    let picker = Picker::default();
    assert!(run(root, Bazel, &picker, "Targets").contains("//:build_message"));
    run(root, Bazel, &picker, "Build");
    assert_eq!(
        fs::read_to_string(root.join("bazel-bin/greeting.txt")).unwrap(),
        "built with Bazel\n"
    );
    run(root, Bazel, &picker, "Clean");
    assert!(!root.join("bazel-bin/greeting.txt").exists());
}
