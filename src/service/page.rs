//! Translate a bounded Suyori page into an upstream page and a filtered offset.

use suyori_contracts::connectrpc::ConnectError;
use suyori_contracts::suyori::common::v1::{PageRequest, PageResponse};

use crate::tmdb::{MAX_PAGE, PageMeta};

pub(super) struct Cursor {
    pub(super) page: u32,
    offset: usize,
    size: usize,
}

impl Cursor {
    pub(super) fn parse(req: Option<&PageRequest>) -> Result<Self, ConnectError> {
        let token = req.map(|p| p.page_token.trim()).unwrap_or_default();
        let size = req
            .map(|p| p.page_size as usize)
            .filter(|n| *n != 0)
            .unwrap_or(usize::MAX);
        if token.is_empty() {
            return Ok(Self {
                page: 1,
                offset: 0,
                size,
            });
        }
        let invalid = || ConnectError::invalid_argument("invalid TMDB page token");
        let (raw, offset) = token.split_once(':').unwrap_or((token, "0"));
        if !raw
            .bytes()
            .chain(offset.bytes())
            .all(|b| b.is_ascii_digit())
        {
            return Err(invalid());
        }
        let page = raw.parse::<u32>().map_err(|_| invalid())?;
        if !(1..=MAX_PAGE).contains(&page) {
            return Err(invalid());
        }
        let offset = offset.parse::<usize>().map_err(|_| invalid())?;
        Ok(Self { page, offset, size })
    }

    pub(super) fn apply<T>(
        self,
        mut rows: Vec<T>,
        meta: PageMeta,
    ) -> Result<(Vec<T>, PageResponse), ConnectError> {
        if self.offset > rows.len() {
            return Err(ConnectError::invalid_argument("stale TMDB page token"));
        }
        let mut rows = if self.offset == 0 {
            rows
        } else {
            rows.split_off(self.offset)
        };
        let next_page_token = if rows.len() > self.size {
            rows.truncate(self.size);
            format!("{}:{}", self.page, self.offset + self.size)
        } else {
            meta.next_page_token
        };
        Ok((
            rows,
            PageResponse {
                next_page_token,
                total_size: meta.total_size,
                ..Default::default()
            },
        ))
    }
}
