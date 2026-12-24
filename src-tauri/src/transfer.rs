//! O andamento de um download, lido do que as três CLIs escrevem.

/// Um retrato do download, atualizado cerca de uma vez por segundo.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Transfer {
    /// De 0 a 1.
    pub progress: f64,
    pub done: Option<i64>,
    pub total: Option<i64>,
    /// Bytes por segundo.
    pub speed: Option<i64>,
    /// Segundos que faltam, pela conta da própria CLI.
    pub left: Option<i64>,
    /// O que veio pela internet. Uma verificação sem problemas não baixa nada.
    pub downloaded: i64,
    /// Quanto a loja disse que seria baixado. O gogdl conta o que grava no disco, que é
    /// mais; com isto, o total na tela é o mesmo que a pessoa viu antes de instalar.
    pub download: Option<i64>,
}

fn number(text: &str) -> Option<f64> {
    let digits: String = text
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    digits.parse().ok()
}

fn after<'a>(line: &'a str, mark: &str) -> Option<&'a str> {
    Some(line.split_once(mark)?.1)
}

/// "Downloaded: 12.50 MiB", em bytes.
fn mebibytes(line: &str, mark: &str) -> Option<i64> {
    Some((number(after(line, mark)?)? * 1024.0 * 1024.0) as i64)
}

/// "01:02:03", em segundos.
fn clock(text: &str) -> Option<i64> {
    let mut parts = text.trim().splitn(3, ':');
    let mut part = || number(parts.next()?).map(|n| n as i64);
    Some(part()? * 3600 + part()? * 60 + part()?)
}

impl Transfer {
    /// `true` quando a linha mudou o que aparece na tela.
    pub fn read(&mut self, line: &str) -> bool {
        if let Some(bytes) = mebibytes(line, "Download size: ") {
            self.total = Some(bytes);
            return false;
        }
        if let Some(rest) = after(line, "Verification progress: ") {
            // "3/10 (30.0%) [120.0 MiB/s]"
            let Some(percent) = after(rest, "(").and_then(number) else {
                return false;
            };
            self.progress = (percent / 100.0).clamp(0.0, 1.0);
            return true;
        }
        if let Some(rest) = after(line, "Progress: ") {
            let Some(percent) = number(rest) else {
                return false;
            };
            self.progress = (percent / 100.0).clamp(0.0, 1.0);
            // O gogdl e o Nile escrevem "42.10 1024/2048"; o Legendary, "42.10% (1/2)",
            // que são pedaços e não bytes.
            if !rest.contains('%')
                && let Some((done, total)) = rest
                    .split(',')
                    .next()
                    .and_then(|part| part.split_whitespace().nth(1))
                    .and_then(|pair| pair.split_once('/'))
                && let (Ok(done), Ok(total)) = (done.parse(), total.parse())
            {
                (self.done, self.total) = (Some(done), Some(total));
            }
            if rest.contains('%') || self.download.is_some() {
                self.total = self.download.or(self.total);
                self.done = self
                    .total
                    .map(|total| (total as f64 * self.progress) as i64);
            }
            self.left = after(rest, "ETA: ").and_then(clock);
            return true;
        }
        if let Some(bytes) = mebibytes(line, "Downloaded: ") {
            self.downloaded = bytes;
        } else if let Some(rest) = after(line, "+ Download") {
            self.speed = mebibytes(rest, "- ");
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: i64 = 1024 * 1024;

    fn read(lines: &[&str]) -> Transfer {
        let mut transfer = Transfer::default();
        for line in lines {
            transfer.read(line);
        }
        transfer
    }

    #[test]
    fn reads_legendary() {
        let found = read(&[
            "[cli] INFO: Install size: 900.00 MiB",
            "[cli] INFO: Download size: 400.00 MiB (Compression savings: 55.6%)",
            "[DLManager] INFO: = Progress: 25.00% (10/40), Running for 00:00:10, ETA: 01:02:03",
            "[DLManager] INFO:  - Downloaded: 100.00 MiB, Written: 200.00 MiB",
            "[DLManager] INFO:  + Download\t- 12.50 MiB/s (raw) / 20.00 MiB/s (decompressed)",
        ]);
        assert_eq!(
            found,
            Transfer {
                progress: 0.25,
                done: Some(100 * MIB),
                total: Some(400 * MIB),
                speed: Some(12 * MIB + MIB / 2),
                left: Some(3723),
                downloaded: 100 * MIB,
                download: None,
            }
        );
        assert_eq!(
            read(&["Verification progress: 3/10 (30.0%) [120.0 MiB/s]\t"]).progress,
            0.3
        );
    }

    #[test]
    fn reads_gogdl_and_nile() {
        let found = read(&[
            "[PROGRESS] INFO: = Progress: 50.00 1024/2048, Running for: 00:00:01, ETA: 00:00:09",
            "[PROGRESS] INFO: = Downloaded: 1.00 MiB, Written: 2.00 MiB",
            "[PROGRESS] INFO:  + Download\t- 3.00 MiB/s",
        ]);
        assert_eq!((found.done, found.total), (Some(1024), Some(2048)));
        assert_eq!((found.speed, found.left), (Some(3 * MIB), Some(9)));
        assert_eq!(found.downloaded, MIB);
        assert!(!Transfer::default().read("Downloading"));

        // O gogdl grava 2048, mas a loja disse que baixa 1000.
        let mut found = Transfer {
            download: Some(1000),
            ..Transfer::default()
        };
        found.read("[PROGRESS] INFO: = Progress: 50.00 1024/2048, Running for: 00:00:01");
        assert_eq!((found.done, found.total), (Some(500), Some(1000)));
    }
}
