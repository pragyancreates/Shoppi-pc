use std::process::Command;

pub(super) type Capture<T> = Result<T, &'static str>;
const UNAVAILABLE: &str =
    "Camera unavailable or access denied. Check permissions or enter manually.";
const PICKER: &str = "Photo picker unavailable. Enter manually.";
const CANCEL: &str = "Selection cancelled. Serial entry unchanged.";

#[cfg(windows)]
fn powershell(script: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new("powershell.exe");
    command.creation_flags(0x08000000).args([
        "-NoProfile",
        "-NonInteractive",
        "-STA",
        "-Command",
        script,
    ]);
    command
}

pub(super) fn camera() -> Capture<Vec<u8>> {
    #[cfg(windows)]
    let mut command = powershell(include_str!("camera.ps1"));
    #[cfg(not(windows))]
    let mut command = {
        let mut cmd = Command::new("timeout");
        cmd.args([
            "12",
            "ffmpeg",
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "v4l2",
            "-i",
            "/dev/video0",
            "-frames:v",
            "1",
            "-f",
            "image2pipe",
            "-c:v",
            "mjpeg",
            "pipe:1",
        ]);
        cmd
    };
    let out = command.output().map_err(|_| UNAVAILABLE)?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err(UNAVAILABLE);
    }
    Ok(out.stdout)
}

pub(super) fn photo() -> Capture<Vec<u8>> {
    #[cfg(windows)]
    let output = powershell(
        r#"
        $ErrorActionPreference='Stop'
        Add-Type -AssemblyName System.Windows.Forms
        $dialog = New-Object System.Windows.Forms.OpenFileDialog
        $dialog.Title='Choose serial photo'
        $dialog.Filter='Photos|*.png;*.jpg;*.jpeg'
        if ($dialog.ShowDialog() -ne 'OK') { exit 2 }
        [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
        [Console]::Write($dialog.FileName)
    "#,
    )
    .output();
    #[cfg(not(windows))]
    let output = Command::new("zenity")
        .args([
            "--file-selection",
            "--title=Choose serial photo",
            "--file-filter=Photos | *.png *.jpg *.jpeg *.PNG *.JPG *.JPEG",
        ])
        .output();
    let out = output.map_err(|_| PICKER)?;
    if !out.status.success() {
        return Err(
            if out.status.code() == Some(if cfg!(windows) { 2 } else { 1 }) {
                CANCEL
            } else {
                PICKER
            },
        );
    }
    let path = std::str::from_utf8(&out.stdout)
        .map_err(|_| PICKER)?
        .trim_end_matches(['\r', '\n']);
    if path.starts_with(r"\\") || path.starts_with("//") {
        return Err("Choose a local photo.");
    }
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "Cannot open photo. Check permissions.")?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(PICKER);
    }
    let mut bytes = Vec::new();
    file.take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PICKER)?;
    Ok(bytes)
}

#[test]
fn hosted_picker_accepts_local_photo_and_cancels_without_input() {
    if std::env::var_os("SHOPPI_PICKER_TEST").is_none() {
        return;
    }
    let path = std::env::temp_dir().join("shoppi-picker.png");
    let img = image::GrayImage::new(12, 12);
    img.save(&path).unwrap();
    for cancel in [false, true] {
        let path = path.clone();
        let keys = std::thread::spawn(move || {
            #[cfg(windows)]
            let status = powershell(
                r#"
                $ErrorActionPreference='Stop'
                Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
                $root=[Windows.Automation.AutomationElement]::RootElement
                $scope=[Windows.Automation.TreeScope]::Descendants
                $name=[Windows.Automation.AutomationElement]::NameProperty
                $title=[Windows.Automation.PropertyCondition]::new($name,'Choose serial photo')
                $id=[Windows.Automation.AutomationElement]::AutomationIdProperty
                $kind=[Windows.Automation.AutomationElement]::ControlTypeProperty
                $edit=[Windows.Automation.PropertyCondition]::new($kind,[Windows.Automation.ControlType]::Edit)
                $button=[Windows.Automation.PropertyCondition]::new($id,$(if($env:PICK_FILE){'1'}else{'2'}))
                for($i=0;$i -lt 80;$i++){
                    Start-Sleep -Milliseconds 200
                    $window=$root.FindFirst([Windows.Automation.TreeScope]::Children,$title)
                    if(!$window){continue}
                    $action=$window.FindFirst($scope,$button)
                    if(!$action){continue}
                    if($env:PICK_FILE){
                        $input=$window.FindAll($scope,$edit) | Where-Object {
                            $_.Current.Name -like 'File name*' -or $_.Current.AutomationId -eq '1001'
                        } | Select-Object -First 1
                        if(!$input){continue}
                        $input.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($env:PICK_FILE)
                        Start-Sleep -Milliseconds 300
                    }
                    $action.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
                    exit 0
                }
                exit 1
            "#,
            )
            .env(
                "PICK_FILE",
                if cancel {
                    String::new()
                } else {
                    path.display().to_string()
                },
            )
            .status()
            .unwrap();
            #[cfg(not(windows))]
            let status=Command::new("bash").args(["-ec",r#"
                w=$(timeout 15 xdotool search --sync --onlyvisible --name 'Choose serial photo' | head -1)
                xdotool windowfocus --sync "$w"
                sleep .6
                if [ -n "$PICK_FILE" ]; then
                    xdotool key ctrl+l
                    sleep .3
                    xdotool type --delay 20 "$PICK_FILE"
                    sleep .6
                    xdotool key Return
                else
                    xdotool key Escape
                fi
            "#]).env("PICK_FILE",if cancel{String::new()}else{path.display().to_string()}).status().unwrap();
            assert!(status.success());
        });
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(photo());
        });
        keys.join().unwrap();
        let result = receiver
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap();
        if cancel {
            assert_eq!(result, Err(CANCEL))
        } else {
            assert_eq!(
                result.unwrap(),
                std::fs::read(std::env::temp_dir().join("shoppi-picker.png")).unwrap()
            )
        }
    }
    assert!(
        camera().is_err(),
        "Hosted synthetic runner unexpectedly has a camera"
    );
}
