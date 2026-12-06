// SPDX-License-Identifier: MPL-2.0

//! Path resolution: the longest open root that prefixes the path, then each token against a site's children: the exact
//! display name (the `;n`-th occurrence), else a unique case-insensitive match.

use super::*;

impl Session {
    /// Resolves a VFS path against the open roots: the longest open root that prefixes it, then each token; an entry
    /// matches its exact display name (the `;n`-th occurrence), else a unique case-insensitive match.
    ///
    /// # Errors
    /// [`Error::InvalidArg`] for a malformed path; [`Error::NotFound`] when a root or a segment does not exist (a
    /// diagnostic names the resolved prefix).
    pub fn resolve(&self, path: &str, ctx: &OpCtx<'_>) -> Result<NodeId, Error> {
        let sp = split(path).map_err(|_| Error::InvalidArg {
            what: "a malformed VFS path",
        })?;
        let (root, rest) = {
            let roots = lock(&self.roots);
            let best = roots
                .iter()
                .map(|(h, id)| (escape_host(h), *id))
                .filter(|(h, _)| {
                    sp.head == *h
                        || sp
                            .head
                            .strip_prefix(h.as_str())
                            .is_some_and(|r| r.starts_with('/') || h.ends_with('/') || h.ends_with('\\'))
                })
                .max_by_key(|(h, _)| h.len());
            let (h, id) = best.ok_or(Error::NotFound)?;
            (
                id,
                sp.head
                    .get(h.len()..)
                    .unwrap_or_default()
                    .trim_start_matches('/')
                    .to_owned(),
            )
        };
        let mut tokens = if rest.is_empty() {
            Vec::new()
        } else {
            parse_inner(&rest).map_err(|_| Error::InvalidArg {
                what: "a malformed VFS path",
            })?
        };
        tokens.extend(sp.tokens);
        let mut n = root;
        let mut descent: Option<Option<String>> = None;
        for tok in tokens {
            match tok {
                Token::Descent(forced) => descent = Some(forced),
                tok => {
                    n = self.lookup(n, descent.take(), &tok, ctx).inspect_err(|_| {
                        ctx.emit(codes::REG0005.diag("a path segment does not resolve").note(format!(
                            "resolved prefix: {}",
                            self.path_of(n).map_or_else(|_| String::new(), |p| p.to_string())
                        )));
                    })?;
                }
            }
        }
        if let Some(forced) = descent {
            let slot = self.slot(n)?;
            let f = self.forced_id(forced.as_deref())?;
            self.interp(&slot, f, ctx)?;
        }
        Ok(n)
    }

    fn forced_id(&self, forced: Option<&str>) -> Result<Option<FormatId>, Error> {
        forced
            .map(|id| self.registry.format_named(id).map(|f| f.id()).ok_or(Error::NotFound))
            .transpose()
    }

    fn lookup(
        &self,
        n: NodeId,
        descent: Option<Option<String>>,
        tok: &Token,
        ctx: &OpCtx<'_>,
    ) -> Result<NodeId, Error> {
        let slot = self.slot(n)?;
        let sites: Vec<Site> = match descent {
            Some(forced) => {
                let f = self.forced_id(forced.as_deref())?;
                let interp = self.interp(&slot, f, ctx)?;
                vec![Site(interp.ns.clone().ok_or(Error::NotFound)?, 0)]
            }
            // nothing hangs off a file without a descent
            None => match &slot.cells.place {
                Place::Dir(ns, d) => vec![Site(Arc::clone(ns), *d)],
                Place::Given(ns) => vec![Site(Arc::clone(ns), 0)],
                Place::Bytes | Place::Empty => Vec::new(),
            },
        };
        for site in &sites {
            let kids = self.site_kids(site);
            if let Some(pos) = self.match_kid(site, &kids, tok, ctx)? {
                return self.ns_child(&site.0, site.1, pos, ctx);
            }
        }
        Err(Error::NotFound)
    }

    fn kid_name(&self, site: &Site, kid: &Kid) -> Result<(bool, String, Option<String>), Error> {
        // (is a view, name, view argument)
        let Site(ns, d) = site;
        Ok(match kid {
            Kid::ContainerView(i) => {
                let v = ns.views.get(*i).ok_or(Error::Internal)?;
                (true, v.name.to_owned(), v.arg.as_deref().map(str::to_owned))
            }
            Kid::SetView(k) => {
                let m = self.set_matches(ns, *d).get(*k).cloned().ok_or(Error::Internal)?;
                let s = self.registry.sets().get(m.set).ok_or(Error::Internal)?;
                (true, s.view().to_owned(), None)
            }
            Kid::Item(Item::Dir(sd)) => (
                false,
                ns.dir(*sd).map(|x| x.name.display().to_owned()).unwrap_or_default(),
                None,
            ),
            Kid::Item(Item::Entry(e)) => (
                false,
                leaf_name(ns.container.entries().get(*e)).display().to_owned(),
                None,
            ),
        })
    }

    fn match_kid(&self, site: &Site, kids: &[Kid], tok: &Token, ctx: &OpCtx<'_>) -> Result<Option<usize>, Error> {
        let mut names = Vec::with_capacity(kids.len());
        for k in kids {
            names.push(self.kid_name(site, k)?);
        }
        match tok {
            Token::View { name, arg } => Ok(names
                .iter()
                .position(|(v, n, a)| *v && n == name && a.as_deref() == arg.as_deref())),
            Token::Entry { raw, dup } => {
                let want = String::from_utf8_lossy(raw);
                let exact: Vec<usize> = names
                    .iter()
                    .enumerate()
                    .filter(|(_, (v, n, _))| !v && (n.as_bytes() == raw.as_slice() || *n == want))
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&i) = (*dup as usize).checked_sub(1).and_then(|k| exact.get(k)) {
                    return Ok(Some(i));
                }
                if *dup == 1 && exact.is_empty() {
                    let lower = want.to_lowercase();
                    let ci: Vec<usize> = names
                        .iter()
                        .enumerate()
                        .filter(|(_, (v, n, _))| !v && n.to_lowercase() == lower)
                        .map(|(i, _)| i)
                        .collect();
                    if let [only] = ci.as_slice() {
                        return Ok(Some(*only));
                    }
                    if ci.len() > 1 {
                        ctx.emit(codes::SET0002.diag("an ambiguous case-insensitive match: not resolved"));
                    }
                }
                Ok(None)
            }
            Token::Descent(_) => Ok(None),
        }
    }
}
