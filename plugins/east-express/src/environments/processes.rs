//! Fresh process inventory and guarded termination on the project host.
use super::model::Process;
use openidea_plugin::{Error, Invocation, ProcessOutput};
const QUERY: &str = r#"
$ErrorActionPreference = 'Stop'
$session = (Get-Process -Id $PID).SessionId
$records = @(Get-Process -Name FME,OEService,OEExecTask -ErrorAction SilentlyContinue |
    Sort-Object ProcessName, Id |
    ForEach-Object {
        $window = $null
        if ($_.SessionId -eq $session) {
            $window = $_.MainWindowHandle -ne [IntPtr]::Zero
        }
        @{ name = $_.ProcessName; pid = $_.Id; session = $_.SessionId; window = $window }
    })
ConvertTo-Json -InputObject $records -Compress
"#;

pub(super) fn inventory(ctx: &Invocation) -> Result<Vec<Process>, Error> {
    let output = run_powershell(ctx, QUERY)?;
    if output.status != Some(0) {
        return Err(Error::Failed("Не удалось получить список процессов Windows.".into()));
    }
    serde_json::from_str(&output.stdout)
        .map_err(|_| Error::Failed("Не удалось прочитать список процессов Windows.".into()))
}

/// Force-stops an OE process identified by its PID and expected executable name.
pub(super) fn stop(ctx: &Invocation, target: super::model::ProcessTarget) -> Result<(), Error> {
    let pid = target.pid();
    let name = target.executable();
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $process = Get-Process -Id {pid} -ErrorAction SilentlyContinue; \
         if ($null -eq $process -or $process.ProcessName -ne '{name}') {{ exit 3 }}; \
         Stop-Process -InputObject $process -Force; \
         if (-not $process.WaitForExit(3000)) {{ exit 4 }}"
    );
    match run_powershell(ctx, &script)?.status {
        Some(0) => Ok(()),
        Some(3) => Err(Error::NotFound(format!("Процесс {name}.exe с PID {pid} не найден."))),
        Some(4) => Err(Error::Failed(format!("Процесс {name}.exe с PID {pid} не завершился за 3 секунды."))),
        _ => Err(Error::Failed(format!("Не удалось завершить {name}.exe с PID {pid}."))),
    }
}

fn run_powershell(ctx: &Invocation, script: &str) -> Result<ProcessOutput, Error> {
    let project = ctx.project().ok_or("Откройте проект для работы с процессами.")?;
    let args = ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", script].map(str::to_owned);
    project.run_process("powershell", &args, None).map_err(|error| match error {
        Error::Denied(_) => Error::Failed("Разрешите PowerShell в настройках плагина для работы с процессами.".into()),
        other => other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::views::{Body, Views};
    use openidea_plugin::{ProcessOutput, mock::MockHost};
    fn force_stop_process(ctx: &Invocation, pid: u32, executable: &str) -> Result<(), Error> {
        super::super::Service.force_stop_process(ctx, pid, executable)
    }

    #[test]
    fn force_stop_rejects_unrelated_processes_and_reports_stale_targets() {
        let mock = MockHost::install().with_capabilities(&["project.read", "process:powershell"]);
        mock.on_process("powershell", |args, _| {
            let script = args.last().unwrap();
            assert!(script.contains("Get-Process -Id 42"));
            assert!(script.contains("ProcessName -ne 'FME'"));
            assert!(script.contains("Stop-Process -InputObject $process -Force"));
            Ok(ProcessOutput { status: Some(3), stdout: String::new(), stderr: String::new() })
        });
        let context = mock.invocation();
        assert!(matches!(force_stop_process(&context, 1, "explorer.exe"), Err(Error::Invalid(_))));
        assert!(matches!(force_stop_process(&context, 42, "fme.exe"), Err(Error::NotFound(_))));
    }

    #[test]
    fn shows_processes_without_windows_and_distinguishes_other_sessions() {
        let mock = MockHost::install().with_capabilities(&["project.read", "process:powershell"]);
        mock.on_process("powershell", |args, _| {
            assert_eq!(args.last().unwrap(), QUERY);
            Ok(ProcessOutput {
                status: Some(0),
                stdout: r#"[{"name":"FME","pid":42,"session":1,"window":false},{"name":"OEService","pid":81,"session":0,"window":null}]"#.into(),
                stderr: String::new(),
            })
        });
        let Body::List(items) =
            crate::EastExpress::default().render("running-clients", None, &mock.invocation()).unwrap().body
        else {
            panic!("expected process inventory")
        };
        assert_eq!(items[0].label, "FME.exe");
        assert_eq!(items[0].detail.as_deref(), Some("PID\u{a0}42 · без\u{a0}окна"));
        assert_eq!(items[1].detail.as_deref(), Some("PID\u{a0}81 · сеанс\u{a0}0"));
    }
}
