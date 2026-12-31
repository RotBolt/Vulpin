// Launched as a Java source file against an installed Kotlin 2.3 JVM compiler.
// Only the compiler and its own dependencies are on the helper's classpath.
import com.intellij.lang.LighterASTNode;
import com.intellij.openapi.util.Disposer;
import com.intellij.openapi.util.Ref;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import org.jetbrains.kotlin.KtSourceElement;
import org.jetbrains.kotlin.cli.common.arguments.K2JVMCompilerArguments;
import org.jetbrains.kotlin.cli.common.fir.FirDiagnosticsCompilerResultsReporter;
import org.jetbrains.kotlin.cli.common.messages.*;
import org.jetbrains.kotlin.cli.jvm.K2JVMCompiler;
import org.jetbrains.kotlin.cli.pipeline.ArgumentsPipelineArtifact;
import org.jetbrains.kotlin.cli.pipeline.jvm.*;
import org.jetbrains.kotlin.config.Services;
import org.jetbrains.kotlin.fir.FirElement;
import org.jetbrains.kotlin.fir.declarations.*;
import org.jetbrains.kotlin.fir.expressions.*;
import org.jetbrains.kotlin.fir.pipeline.SingleModuleFrontendOutput;
import org.jetbrains.kotlin.fir.references.FirResolvedNamedReference;
import org.jetbrains.kotlin.fir.renderer.*;
import org.jetbrains.kotlin.fir.types.*;
import org.jetbrains.kotlin.fir.visitors.FirVisitor;
import org.jetbrains.kotlin.lexer.KtTokens;

class StrandK2 extends FirVisitor<Void,Void> implements MessageCollector {
    private final Map<String,Integer> sources = new HashMap<>();
    private int caret, smallest = Integer.MAX_VALUE, diagnostics;
    private boolean errors;
    private String inferred;
    private FirDeclaration target;

    // Fields crossing the subprocess boundary are single-line and bounded.
    private static String field(String value) {
        return value.substring(0, Math.min(value.length(), 2048)).replaceAll("\\p{Cntrl}", " ");
    }

    public boolean hasErrors() { return errors; }
    public void clear() { errors = false; }

    public void report(CompilerMessageSeverity level, String text, CompilerMessageSourceLocation at) {
        if (!level.isError() && !level.isWarning()) return;
        errors |= level.isError();
        Integer index = at == null ? null : sources.get(at.getPath());
        if (index == null || at.getLine() < 1 || at.getColumn() < 1) {
            if (level.isError()) System.out.println("fatal\t" + field(text));
            return;
        }
        if (diagnostics++ < 256) {
            System.out.println((level.isError() ? "error" : "warning") + "\t" + index
                + "\t" + at.getLine() + "\t" + at.getColumn() + "\t" + field(text));
        }
    }

    // Only consider real named expressions and declarations under the caret.
    // Prefer the smallest source range so nested calls select the inner result.
    public Void visitElement(FirElement e, Void unused) {
        KtSourceElement src = e.getSource();
        if (src != null && src.getStartOffset() <= caret && caret <= src.getEndOffset()
                && src.getEndOffset() - src.getStartOffset() < smallest) {
            ConeKotlinType type = null;
            FirDeclaration declaration = null;
            String name = null;
            if (e instanceof FirQualifiedAccessExpression access
                    && access.getCalleeReference() instanceof FirResolvedNamedReference ref) {
                type = access.getConeTypeOrNull();
                declaration = ref.getResolvedSymbol().getFir();
                name = ref.getName().asString();
            } else if ((e instanceof FirProperty || e instanceof FirNamedFunction || e instanceof FirValueParameter)
                    && e instanceof FirCallableDeclaration decl
                    && decl.getReturnTypeRef() instanceof FirResolvedTypeRef ref) {
                type = ref.getConeType();
                name = decl.getSymbol().getName().asString();
            } else if (e instanceof FirLiteralExpression literal) {
                type = literal.getConeTypeOrNull();
            }
            if (type != null && !(type instanceof ConeErrorType)) {
                var value = new StringBuilder();
                new ConeTypeRendererForReadability(value, Map.of(), ConeIdShortRenderer::new).render(type, "");
                inferred = (name == null ? "" : name + ": ") + value;
                smallest = src.getEndOffset() - src.getStartOffset();
                target = declaration;
            }
        }
        e.acceptChildren(this, null);
        return null;
    }

    // Locate the declaration by FIR identity, including overloaded functions.
    // Report only its identifier, never the whole declaration or function body.
    private void definition(FirFile file) {
        int index = sources.get(file.getSourceFile().getPath());
        file.accept(new FirVisitor<Void,Void>() {
            public Void visitElement(FirElement element, Void unused) {
                if (element == target) {
                    var src = target.getSource();
                    var tree = src.getTreeStructure();
                    var children = new Ref<LighterASTNode[]>();
                    int count = tree.getChildren(src.getLighterASTNode(), children);
                    for (int i = 0; i < count; i++) {
                        var child = children.get()[i];
                        if (child.getTokenType() == KtTokens.IDENTIFIER) {
                            System.out.println("def\t" + index + "\t" + child.getStartOffset() + "\t" + child.getEndOffset());
                            break;
                        }
                    }
                    tree.disposeChildren(children.get(), count);
                    target = null;
                }
                if (target != null) element.acceptChildren(this, null);
                return null;
            }
        }, null);
    }

    private void analyze(List<String> files) throws Exception {
        for (int i = 0; i < files.size(); i++) sources.put(files.get(i), i);
        var messages = new GroupingMessageCollector(this, false, false);
        var options = new K2JVMCompilerArguments();
        options.setFreeArgs(files);
        options.setClasspath(Files.readString(Path.of("classpath")));
        options.setKotlinHome(System.getProperty("kotlin.home"));
        options.setUseFirLT(true);
        options.setDisableDefaultScriptingPlugin(true);
        var common = Files.readAllLines(Path.of("common"));
        if (!common.isEmpty()) {
            options.setMultiPlatform(true);
            options.setCommonSources(common.toArray(String[]::new));
        }
        var root = Disposer.newDisposable();
        try {
            var cli = new ArgumentsPipelineArtifact<>(options, Services.EMPTY, root, messages,
                new K2JVMCompiler().getDefaultPerformanceManager());
            var config = JvmConfigurationPipelinePhase.INSTANCE.executePhase(cli);
            var front = JvmFrontendPipelinePhase.INSTANCE.executePhase(config);
            messages.flush();
            if (front == null) throw new IllegalStateException("Kotlin frontend unavailable");
            FirDiagnosticsCompilerResultsReporter.INSTANCE.reportToMessageCollector(front.getDiagnosticCollector(), this, false);
            // Kotlin's inline class makes this JVM method name invalid in Java source.
            var getter = Arrays.stream(front.getClass().getMethods())
                .filter(m -> m.getName().startsWith("getFrontendOutput-")).findFirst().orElseThrow();
            var all = new ArrayList<FirFile>();
            for (Object module : (List<?>) getter.invoke(front))
                all.addAll(((SingleModuleFrontendOutput) module).getFir());
            for (var file : all)
                if (files.get(0).equals(file.getSourceFile().getPath())) file.accept(this, null);
            if (inferred != null) System.out.println("type\t" + field(inferred));
            if (target != null && target.getSource() != null)
                for (var file : all) if (target != null) definition(file);
            if (diagnostics > 256) System.out.println("truncated");
        } finally {
            Disposer.dispose(root);
        }
    }

    public static void main(String[] args) throws Exception {
        var helper = new StrandK2();
        helper.caret = Integer.parseInt(args[0]);
        helper.analyze(Files.readAllLines(Path.of("sources")));
        System.out.println("done");
    }
}
