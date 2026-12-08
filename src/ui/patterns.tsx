import { useId, type ComponentProps, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";
import { Button } from "./controls";
import { useOpenUrl } from "./useOpenUrl";
import type { ExternalUrl } from "../externalUrls";

export function FeedbackMessage({ children, tone = "error", variant = "notice", className = "", ...props }: ComponentProps<"div"> & { tone?: "error" | "status"; variant?: "inline" | "notice" | "banner" }) {
  return <div role={tone === "error" ? "alert" : "status"} {...props} className={`feedback-message feedback-${variant} ${className}`.trim()} data-tone={tone}>{children}</div>;
}

export function PageHeader({ title, description, action, before }: { title: string; description: ReactNode; action?: ReactNode; before?: ReactNode }) {
  return <header className="page-header"><div>{before}<h1>{title}</h1><p>{description}</p></div>{action}</header>;
}

/** The heading levels below a page title. */
export type HeadingLevel = 2 | 3 | 4;
const headingTags = { 2: "h2", 3: "h3", 4: "h4" } as const;

/** A heading at a chosen level, for parts that sit at different depths in different places. */
export function Heading({ level, ...props }: ComponentProps<"h2"> & { level: HeadingLevel }) {
  const Tag = headingTags[level];
  return <Tag {...props} />;
}

/** A section's heading, description and optional action. Use a deeper level for a section inside another headed section. */
export function SectionHeader({ title, description, action, headingId, level = 2, ...props }: ComponentProps<"header"> & { title: string; description?: ReactNode; action?: ReactNode; headingId?: string; level?: HeadingLevel }) {
  return <header {...props} className={`section-header ${props.className ?? ""}`.trim()}><div><Heading level={level} id={headingId}>{title}</Heading>{description && <p>{description}</p>}</div>{action}</header>;
}

/** A whole-row action. Rows with several separate actions stay ordinary articles. */
export function ActionRow({ title, description, icon, trailing, className = "", ...props }: Omit<ComponentProps<"button">, "title"> & { title: string; description: ReactNode; icon?: ReactNode; trailing?: ReactNode }) {
  return <Button {...props} className={`action-row ${className}`.trim()}>{icon}<span className="action-row-text"><strong>{title}</strong><small>{description}</small></span>{trailing}<ChevronRight size={18} aria-hidden="true" /></Button>;
}

/** The control receives the IDs and validation state of its label and messages. */
export function FormField({ label, hint, error, children, className = "" }: { label: string; hint?: ReactNode; error?: string; className?: string; children: (props: { id: string; "aria-describedby"?: string; "aria-invalid"?: true }) => ReactNode }) {
  const id = useId();
  const describedBy = [hint && `${id}-hint`, error && `${id}-error`].filter(Boolean).join(" ") || undefined;
  return <div className={`field ${className}`.trim()}><label htmlFor={id}>{label}</label>{children({ id, "aria-describedby": describedBy, "aria-invalid": error ? true : undefined })}{hint && <p id={`${id}-hint`} className="setting-note">{hint}</p>}{error && <FeedbackMessage id={`${id}-error`} variant="inline">{error}</FeedbackMessage>}</div>;
}

/**
 * A link to a web page, opened in the system browser. The webview opens no
 * links itself, so a plain link does nothing. The error sits inline so the
 * link can stay inside a sentence.
 */
export function WebLink({ href, className, children }: { href: ExternalUrl; className?: string; children: ReactNode }) {
  const page = useOpenUrl(href);
  return <><a href={href} className={className} target="_blank" rel="noreferrer" onClick={(event) => { event.preventDefault(); if (!page.busy) void page.open(); }}>{children}</a>
    {page.failed && <span role="alert" className="field-error"> Could not open the page in your browser. Try again when your browser is available.</span>}</>;
}
