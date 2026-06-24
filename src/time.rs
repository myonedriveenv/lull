pub struct Time {
    inner: Option<(u8, u8, u8)>,
}

impl Time {
    pub fn now() -> Self {
        let mut t: libc::time_t = 0;
        let mut tm = unsafe { std::mem::zeroed::<libc::tm>() };
        unsafe {
            if libc::time(&mut t) == -1 {
                return Self { inner: None };
            }
            if libc::localtime_r(&t, &mut tm).is_null() {
                return Self { inner: None };
            }
        }
        Self {
            inner: Some((tm.tm_hour as u8, tm.tm_min as u8, tm.tm_sec as u8)),
        }
    }
}

impl std::fmt::Display for Time {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.inner {
            Some((h, m, s)) => write!(f, "{h:02}:{m:02}:{s:02}"),
            None => f.write_str("??:??:??"),
        }
    }
}
