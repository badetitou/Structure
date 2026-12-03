# Draft issue for badetitou/model (not filed)

**Title:** Record class decorators and annotations as entity properties (TypeScript, Java)

Structure (`structure-model`) classifies top-level entities with rules such as
`any_annotation = ["Component", "Injectable"]`. With Model 0.11 the TypeScript
frontend records decorators only on HTTP endpoints; a class's `@Component`,
`@Injectable`, `@NgModule` are not in the Model. Structure therefore reads the
source text (`classify_with`) and scans the lines above the class, which fails
for decorators on several lines, comments in between, or hosts that hold no
source files.

**Wanted:** a property `annotations` on class-like entities (class, interface,
enum, method, field), a list of simple decorator names (`["Component"]`,
without `@` or arguments), in source order. The Java frontend already does
this; the TypeScript one should too. Optionally the argument text, as
`annotation.<Name>` = raw argument source.

**Why:** with it, `classify(&Model, ..)` places Angular code from the Model
alone, and the source reader of Structure becomes unnecessary.

**Acceptance:** `@Component({selector: 'x'}) export class A {}` gives entity `A`
with `props["annotations"] == ["Component"]`.
